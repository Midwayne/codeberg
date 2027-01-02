use crate::tools::web::{html_to_markdown, html_to_text, DEFAULT_MAX_CHARS};

#[test]
fn strips_non_content_tags_and_decodes_entities() {
    let html = r#"
      <html>
        <head>
          <title>Docs &amp; Guides</title>
          <style>.x { color: red; }</style>
        </head>
        <body>
          <!-- secret comment -->
          <script>console.log("nope")</script>
          <noscript>enable js</noscript>
          <svg><text>vector noise</text></svg>
          <h1>Hello</h1>
          <p>First paragraph.</p>
          <p>Second &mdash; entity &#65; and hex &#x42;.</p>
        </body>
      </html>
    "#;

    let page = html_to_text(html);

    assert_eq!(page.title, "Docs & Guides");
    assert!(!page.text.contains("console.log"));
    assert!(!page.text.contains("color: red"));
    assert!(!page.text.contains("enable js"));
    assert!(!page.text.contains("vector noise"));
    assert!(!page.text.contains("secret comment"));
    assert!(page.text.contains("# Hello"));
    assert!(page.text.contains("First paragraph."));
    assert!(page.text.contains("Second — entity A and hex B."));
}

#[test]
fn preserves_headings_links_lists_and_code_blocks() {
    let html = r#"
      <main>
        <h2>Usage</h2>
        <p>See <a href="https://docs.rs/tokio">Tokio docs</a> and <a href="javascript:alert(1)">bad</a>.</p>
        <ul>
          <li>First <code>item</code></li>
          <li>Second item</li>
        </ul>
        <pre><code>fn main() {
    println!("hi");
}</code></pre>
      </main>
    "#;

    let page = html_to_text(html);

    assert!(page.text.contains("## Usage"));
    assert!(page.text.contains("[Tokio docs](https://docs.rs/tokio)"));
    assert!(page.text.contains("and bad."));
    assert!(!page.text.contains("javascript:"));
    assert!(page.text.contains("- First `item`"));
    assert!(page.text.contains("- Second item"));
    assert!(page
        .text
        .contains("```\nfn main() {\n    println!(\"hi\");\n}\n```"));
}

#[test]
fn isolates_main_or_largest_article_and_drops_chrome() {
    let with_main = "<body><nav>Home</nav><main><p>real</p></main><footer>copy</footer></body>";
    assert_eq!(html_to_text(with_main).text, "real");

    let with_articles =
        "<article>tiny</article><article><p>the long article body here</p></article>";
    assert_eq!(
        html_to_text(with_articles).text,
        "the long article body here"
    );

    let no_main = "<header>nav</header><div><p>body text</p></div><footer>legal</footer>";
    assert_eq!(html_to_text(no_main).text, "body text");
}

#[test]
fn enforces_max_chars_cap_on_unicode_boundaries() {
    let repeated = "é".repeat(DEFAULT_MAX_CHARS + 50);
    let html = format!("<p>{repeated}</p>");

    let (page, truncated) = html_to_markdown(&html, DEFAULT_MAX_CHARS);

    assert!(truncated);
    assert!(page.text.ends_with("\n\n[truncated]"));
    let prefix = page.text.strip_suffix("\n\n[truncated]").unwrap();
    assert_eq!(prefix.chars().count(), DEFAULT_MAX_CHARS);
}

#[test]
fn avoids_double_decoding_href_and_strips_nul_numeric_entities() {
    let html = r#"
      <main>
        <p><a href="https://example.com/?a=1&amp;amp;b=2">A &amp; B</a></p>
        <p>clean&#0;text&#x0;here&#0;CB_CODE_0&#0;</p>
        <pre>secret_code</pre>
      </main>
    "#;

    let page = html_to_text(html);

    assert!(page
        .text
        .contains("[A & B](https://example.com/?a=1&amp;b=2)"));
    assert!(!page.text.contains('\0'));
    assert!(page.text.contains("cleantexthereCB_CODE_0"));
}
