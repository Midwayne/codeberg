use super::{Input, Parsers};
use crate::workspace::Repo;
use std::path::Path;

fn chunks(name: &str, data: &str) -> Vec<(&'static str, String)> {
    let repo = Repo {
        key: "app".into(),
        root: "/".into(),
    };
    let path = Path::new(name);
    let input = Input::for_path(path).expect("indexed extension");

    let parsed = Parsers::default()
        .parse(&repo, path, input, &data.into(), true)
        .unwrap()
        .unwrap();

    parsed
        .chunks
        .into_iter()
        .map(|chunk| (chunk.kind, chunk.symbol))
        .collect()
}

#[test]
fn c_struct_uses_and_forward_declarations_are_not_definitions() {
    let source = "struct point;\n\
                  struct point { int x; };\n\
                  int len(struct point *p) { struct point local; return p->x; }";

    let found = chunks("geo.c", source);
    let structs = found.iter().filter(|(kind, _)| *kind == "struct").count();

    assert_eq!(structs, 1, "{found:?}");
}

#[test]
fn ruby_modules_python_stubs_and_rake_files_are_parsed() {
    assert!(
        chunks("lib/app.rb", "module Billing\n  def self.run; end\nend")
            .contains(&("class", "Billing".into()))
    );
    assert!(chunks("types.pyi", "def run() -> None: ...").contains(&("function", "run".into())));
    assert!(chunks("tasks.rake", "def build; end").contains(&("method", "build".into())));
    assert!(Input::for_path(Path::new("app.gemspec")).is_some());

    // Python's root node is also called `module`, but it is not a class.
    assert!(!chunks("app.py", "x = 1")
        .iter()
        .any(|(kind, _)| *kind == "class"));
}

#[test]
fn jsonc_comments_and_trailing_commas_keep_one_chunk_per_key() {
    let config = "{\n  // options\n  \"compilerOptions\": {\"strict\": true,},\n  \"include\": [\"src\",],\n}\n";

    let found = chunks("tsconfig.json", config);
    let keys: Vec<_> = found
        .iter()
        .map(|(kind, key)| (*kind, key.as_str()))
        .collect();

    assert_eq!(keys, [("key", "compilerOptions"), ("key", "include")]);
}
