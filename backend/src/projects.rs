mod picker;
use super::*;
use axum::{
    body::to_bytes,
    extract::Request,
    http::{Method, Uri},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path, sync::Mutex};
use tower::ServiceExt;

#[derive(Clone, Serialize, Deserialize)]
struct Project {
    id: String,
    name: String,
    roots: Vec<Repo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    directory: Option<PathBuf>,
    #[serde(flatten)]
    extra: HashMap<String, Value>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    version: u32,
    default_id: String,
    legacy_id: String,
    projects: Vec<Project>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    removed: Vec<Value>,
    #[serde(flatten)]
    extra: HashMap<String, Value>,
}

fn marker(path: &Path) -> bool {
    [
        ".git",
        "go.mod",
        "package.json",
        "Cargo.toml",
        "pyproject.toml",
        "setup.py",
        "setup.cfg",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        "Gemfile",
        "CMakeLists.txt",
        "meson.build",
    ]
    .iter()
    .any(|m| path.join(m).exists())
        || path.read_dir().is_ok_and(|mut dir| {
            dir.any(|e| e.is_ok_and(|v| v.path().extension().is_some_and(|ext| ext == "gemspec")))
        })
}

fn discover(root: &Path) -> Vec<Repo> {
    let key = root
        .file_name()
        .unwrap_or(root.as_os_str())
        .to_string_lossy()
        .into_owned();
    let mut roots = vec![Repo {
        key,
        root: root.into(),
    }];
    if marker(root) {
        return roots;
    }
    for entry in files::walk(root, &[], Some(3)).flatten().skip(1) {
        let path = entry.path();
        let rel = path.strip_prefix(root).unwrap();
        if !path.is_dir()
            || rel
                .components()
                .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
            || roots.iter().skip(1).any(|r| path.starts_with(&r.root))
            || !marker(path)
        {
            continue;
        }
        let mut key = entry.file_name().to_string_lossy().into_owned();
        let fallback = rel.to_string_lossy().replace('/', "-");
        if roots.iter().any(|r| r.key == key) {
            key = fallback.clone()
        }
        let mut i = 2;
        while roots.iter().any(|r| r.key == key) {
            key = format!("{fallback}-{i}");
            i += 1;
        }
        roots.push(Repo {
            key,
            root: path.into(),
        });
        if roots.len() > 200 {
            break;
        }
    }
    roots
}

type Runtime = Arc<tokio::sync::OnceCell<Router>>;
struct Manager {
    home: PathBuf,
    worker: Option<WorkerConfig>,
    data: Catalog,
    active: HashMap<String, Runtime>,
    startup_id: Option<String>,
}

pub fn catalog(home: &Path, worker: Option<WorkerConfig>) -> io::Result<Router> {
    startup(home, "", worker)
}

pub fn startup(home: &Path, config: &str, worker: Option<WorkerConfig>) -> io::Result<Router> {
    let mut data: Catalog = match fs::read(home.join("projects.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Catalog {
            version: 1,
            projects: vec![],
            removed: vec![],
            default_id: String::new(),
            legacy_id: String::new(),
            extra: HashMap::new(),
        },
        Err(e) => return Err(e),
    };
    let valid_id = |id: &str| {
        id.len() == 18
            && id
                .strip_prefix("p-")
                .is_some_and(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    if !data.legacy_id.is_empty() && !valid_id(&data.legacy_id) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut ids = std::collections::HashSet::new();
    for p in &mut data.projects {
        if p.roots.is_empty() || !valid_id(&p.id) || !ids.insert(p.id.clone()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if let Some(dir) = &p.directory {
            if dir.is_dir() {
                p.roots = discover(dir)
            }
        }
    }
    if data.version != 1
        || if ids.is_empty() {
            !data.default_id.is_empty()
        } else {
            !ids.contains(&data.default_id)
        }
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut manager = Manager {
        home: home.into(),
        data,
        worker,
        active: HashMap::new(),
        startup_id: None,
    };
    let roots = parse_roots(config)?;
    if !roots.is_empty() {
        let material = roots
            .iter()
            .map(|r| r.root.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\0");
        let id = format!(
            "p-{:.16}",
            format!("{:x}", Sha256::digest(material.as_bytes()))
        );
        let mut data = manager.data.clone();
        if !data.removed.iter().any(|p| p["id"] == id) {
            if !ids.contains(&id) {
                let name = if roots.len() > 1 {
                    "Existing workspace".into()
                } else {
                    roots[0]
                        .root
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                };
                if data.legacy_id.is_empty() {
                    data.legacy_id = id.clone()
                }
                data.projects.push(Project {
                    id: id.clone(),
                    name,
                    roots,
                    directory: None,
                    extra: HashMap::new(),
                });
            }
            data.default_id = id.clone();
            manager.startup_id = Some(id.clone());
            let router = build_router(config, manager.worker.clone(), true)?;
            manager
                .active
                .insert(id, Arc::new(tokio::sync::OnceCell::new_with(Some(router))));
            manager
                .save(data)
                .map_err(|_| io::Error::other("could not persist startup project"))?;
        }
    }
    Ok(Router::new()
        .fallback(route)
        .with_state(Arc::new(Mutex::new(manager))))
}

impl Manager {
    fn save(&mut self, data: Catalog) -> Result<()> {
        fs::create_dir_all(&self.home)?;
        let file = tempfile::NamedTempFile::new_in(&self.home)?;
        serde_json::to_writer_pretty(&file, &data).map_err(io::Error::other)?;
        file.as_file().sync_all()?;
        file.persist(self.home.join("projects.json"))
            .map_err(|e| e.error)?;
        self.data = data;
        Ok(())
    }

    fn view(&self) -> Value {
        let mut v = json!(self.data);
        v["vectorsEnabled"] = json!(self.worker.is_some());
        v
    }

    fn add(&mut self, body: &Value) -> Result<Response> {
        let raw = string(body, "root");
        if !Path::new(raw).is_absolute() || raw.contains(['\r', '\n', '\t', '\0']) {
            return Err(INVALID);
        }
        let dir = fs::canonicalize(raw).map_err(|_| INVALID)?;
        if !dir.is_dir() {
            return Err(INVALID);
        }
        let path = dir.to_str().ok_or(INVALID)?;
        let id = format!("p-{:.16}", format!("{:x}", Sha256::digest(path.as_bytes())));
        if let Some(existing) = self.data.projects.iter().find(|p| p.id == id) {
            return Ok((
                StatusCode::CONFLICT,
                Json(json!({"message":"project already exists","project":existing})),
            )
                .into_response());
        }

        let roots = discover(&dir);
        let mut name = string(body, "name").trim().to_owned();
        if name.is_empty() {
            name = roots[0].key.clone()
        }
        if name.chars().count() > 120 {
            return Err(INVALID);
        }
        let mut data = self.data.clone();
        let mut extra = HashMap::new();
        if let Some(i) = data.removed.iter().position(|r| r["id"] == id) {
            let previous = data.removed.remove(i);
            if let Some(legacy) = previous.get("legacyIndex") {
                extra.insert("legacyIndex".into(), legacy.clone());
            }
        }
        if data.default_id.is_empty() {
            data.default_id = id.clone()
        }
        let project = Project {
            id,
            name,
            roots,
            directory: Some(dir),
            extra,
        };
        data.projects.push(project.clone());
        self.save(data)?;
        Ok((StatusCode::CREATED, Json(project)).into_response())
    }

    fn mutate(&mut self, method: Method, path: &str, body: Value) -> Result<Response> {
        if path == "/projects" && method == Method::POST {
            return self.add(&body);
        }
        let mut parts = path.trim_start_matches("/projects/").split('/');
        let id = parts.next().ok_or(MISSING)?;
        let mut data = self.data.clone();
        let i = data
            .projects
            .iter()
            .position(|p| p.id == id)
            .ok_or(MISSING)?;
        match (method, parts.next()) {
            (Method::POST, Some("retry")) => {
                self.active.remove(id);
                Ok(Json(json!({"ok":true})).into_response())
            }
            (Method::PATCH, None) => {
                let name = string(&body, "name").trim();
                if name.is_empty() || name.chars().count() > 120 {
                    return Err(INVALID);
                }
                data.projects[i].name = name.into();
                self.save(data)?;
                Ok(Json(&self.data.projects[i]).into_response())
            }
            (Method::DELETE, None) => {
                let mode = string(&body, "mode");
                if !matches!(mode, "all" | "index") {
                    return Err(INVALID);
                }
                let project = data.projects.remove(i);
                let dir = self.home.join("projects").join(id);
                if self.home.join("projects").is_symlink()
                    || dir.is_symlink()
                    || project.roots.iter().any(|r| r.root.starts_with(&dir))
                {
                    return Err(FORBIDDEN);
                }
                let mut removed = json!({"id":id});
                if let Some(legacy) = project.extra.get("legacyIndex") {
                    removed["legacyIndex"] = legacy.clone();
                }
                data.removed.push(removed);
                if data.default_id == id {
                    data.default_id = data
                        .projects
                        .first()
                        .map(|p| p.id.clone())
                        .unwrap_or_default();
                }
                if self
                    .active
                    .get(id)
                    .is_some_and(|runtime| Arc::strong_count(runtime) > 1)
                {
                    return Err(Error(409, "PROJECT_BUSY"));
                }
                let previous = self.data.clone();
                self.save(data)?;
                self.active.remove(id);
                let result = (|| -> io::Result<()> {
                    index::clear_remote(&project.roots)?;
                    if self.startup_id.as_deref() == Some(id) {
                        if let Some(base) = self.worker.as_ref().and_then(|w| w.cache.as_ref()) {
                            let mut path = base.as_os_str().to_owned();
                            path.push(".rust-v1");
                            if Path::new(&path).is_file() {
                                fs::remove_file(path)?;
                            }
                        }
                    }
                    clear_local(&dir, mode)
                })();
                if let Err(error) = result {
                    self.save(previous)?;
                    return Err(error.into());
                }
                Ok(Json(self.view()).into_response())
            }
            _ => Err(Error(405, "METHOD_NOT_ALLOWED")),
        }
    }
}

async fn route(State(state): State<Arc<Mutex<Manager>>>, mut req: Request) -> Result<Response> {
    let path = req.uri().path().to_owned();
    if path == "/projects" && req.method() == Method::GET {
        return Ok(Json(state.lock().unwrap().view()).into_response());
    }
    let (id, endpoint) = if let Some(rest) = path.strip_prefix("/projects/") {
        rest.split_once('/').unwrap_or((rest, ""))
    } else {
        ("", path.trim_start_matches('/'))
    };
    if path == "/projects" || endpoint.is_empty() || endpoint == "retry" {
        let host = req
            .headers()
            .get("host")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if let Some(origin) = req.headers().get("origin") {
            if host.is_empty()
                || !(origin == format!("http://{host}").as_str()
                    || origin == format!("https://{host}").as_str())
            {
                return Err(FORBIDDEN);
            }
        }
        let method = req.method().clone();
        let picking = path == "/projects/pick-directory";
        if picking {
            if method != Method::POST {
                return Err(Error(405, "METHOD_NOT_ALLOWED"));
            }
            if !req
                .headers()
                .get("content-type")
                .is_some_and(|v| v.as_bytes().starts_with(b"application/json"))
            {
                return Err(Error(415, "INVALID_CONTENT_TYPE"));
            }
        }
        let bytes = to_bytes(req.into_body(), 8192).await.map_err(|_| INVALID)?;
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).map_err(|_| INVALID)?
        };
        if picking {
            return picker::pick(&body).await;
        }
        return tokio::task::spawn_blocking(move || {
            state.lock().unwrap().mutate(method, &path, body)
        })
        .await
        .map_err(|_| Error(500, "INTERNAL"))?;
    }

    let (runtime, project, worker) = {
        let mut manager = state.lock().unwrap();
        let key = if id.is_empty() {
            manager.data.default_id.as_str()
        } else {
            id
        };
        if key.is_empty() && endpoint == "health" {
            return Ok(Json(json!({"status":"idle","ready":true,"chunks":0})).into_response());
        }
        let project = manager
            .data
            .projects
            .iter()
            .find(|p| p.id == key)
            .ok_or(MISSING)?
            .clone();
        if endpoint == "health" && project.roots.iter().any(|repo| !repo.root.is_dir()) {
            manager.active.remove(&project.id);
            return Ok((StatusCode::SERVICE_UNAVAILABLE,Json(json!({"ready":false,"status":"error","message":"Project directory is unavailable"}))).into_response());
        }
        let runtime = manager
            .active
            .entry(project.id.clone())
            .or_default()
            .clone();
        let worker = manager.worker.clone().map(|mut c| {
            c.cache = Some(
                manager
                    .home
                    .join("projects")
                    .join(&project.id)
                    .join("rust-index"),
            );
            c
        });
        (runtime, project, worker)
    };
    let router = runtime
        .get_or_try_init(|| async move {
            tokio::task::spawn_blocking(move || {
                let config = project
                    .roots
                    .iter()
                    .map(|r| format!("{}\t{}", r.key, r.root.display()))
                    .collect::<Vec<_>>()
                    .join("\n");
                build_router(&config, worker, true)
            })
            .await
            .map_err(io::Error::other)?
        })
        .await?;
    let mut url = format!("/{endpoint}");
    if let Some(q) = req.uri().query() {
        url.push('?');
        url.push_str(q)
    }
    *req.uri_mut() = url.parse::<Uri>().map_err(|_| INVALID)?;
    Ok(router.clone().oneshot(req).await.unwrap())
}

fn clear_local(dir: &Path, mode: &str) -> io::Result<()> {
    let remove = |path: &Path| match fs::remove_dir_all(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    };
    if mode == "all" {
        return remove(dir);
    }
    remove(&dir.join("index"))?;
    match fs::remove_file(dir.join("rust-index.rust-v1")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
