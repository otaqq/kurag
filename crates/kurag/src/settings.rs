//! The settings this server runs with, for the settings page: read only (they are environment variables, changed
//! where kurag is started), each with its variable and where its value came from. A key or password is said to be set
//! or not, never shown, and a URL is shown without the login or query it may carry.

use reqwest::Url;
use serde_json::{Value, json};

use crate::config::{Config, var};

/// A URL without what may be secret in it; as it is when it cannot be read as a URL with a host.
fn shown(url: &str) -> String {
    match Url::parse(url) {
        Ok(mut u) if u.has_host() => {
            let _ = u.set_username("");
            let _ = u.set_password(None);
            let query = u.query().is_some();
            u.set_query(None);
            u.set_fragment(None);
            let s = u.to_string();
            // to_string adds the slash of an empty path
            let s = if url.ends_with('/') {
                s
            } else {
                s.trim_end_matches('/').to_string()
            };
            if query { s + "?…" } else { s }
        }
        _ => "…".into(),
    }
}

/// `[{"group", "rows": [{"var", "value", "from": "env" | "default" | "sources" | "unset"}]}]`; `value` of a secret is
/// true or false. `tasukeai`: the URL and jobs in use (the environment's or the sources file's).
/// `reported`: whether the sources file names the tasukeai in use.
pub fn view(cfg: &Config, tasukeai: Option<(&str, &[String])>, reported: bool) -> Value {
    let row = |name: &str, value: Value, other: &str| {
        let from = if var(name).is_some() { "env" } else { other };
        json!({"var": name, "value": value, "from": from})
    };
    let plain = |name: &str, value: Value| row(name, value, "default");
    let secret = |name: &str, set: bool| json!({"var": name, "value": set, "secret": true, "from": if set { "env" } else { "unset" }});
    let url = |name: &str, u: &Option<String>| row(name, json!(u.as_deref().map(shown)), "unset");
    let or = |v: &str, default: &str| json!(if v.is_empty() { default } else { v });
    let sources = if reported { "sources" } else { "unset" };
    let jobs = match (reported, &tasukeai) {
        (true, _) => "sources",
        (false, Some(_)) => "default",
        (false, None) => "unset",
    };
    json!([
        {"group": "server", "rows": [
            plain("LISTEN", json!(cfg.listen)),
            plain("DATA_DIR", json!(cfg.data_dir.display().to_string())),
            secret("API_KEY", !cfg.api_key.is_empty()),
            secret("HOOK_SECRET", cfg.hook_secret.is_some()),
            row("UI_USER", json!(cfg.ui_user), "unset"),
            secret("UI_PASSWORD", cfg.ui_password.is_some()),
        ]},
        {"group": "embedding", "rows": [
            row("EMBED_URL", json!(shown(&cfg.embed_url)), "unset"),
            row("EMBED_MODEL", json!(cfg.embed_model), "unset"),
            secret("EMBED_API_KEY", cfg.embed_api_key.is_some()),
            plain("EMBED_BATCH", json!(cfg.embed_batch)),
        ]},
        {"group": "index", "rows": [
            plain("VECTOR_BACKEND", or(&cfg.vector_backend, "memory")),
            url("VECTOR_URL", &cfg.vector_url),
            plain("GRAPH_BACKEND", or(&cfg.graph_backend, "sqlite")),
            url("GRAPH_URL", &cfg.graph_url),
            plain("EDGE_NEIGHBOURS", json!(cfg.edge_neighbours)),
            // as written: an f32 0.4 would show as 0.4000000059604645
            plain("EDGE_MIN", json!(cfg.edge_min.to_string())),
        ]},
        {"group": "tasukeai", "rows": [
            row("TASUKEAI_URL", json!(tasukeai.map(|t| shown(t.0))), sources),
            row("TASUKEAI_JOBS", json!(tasukeai.map(|t| t.1.join(", "))), jobs),
            secret("TASUKEAI_API_KEY", cfg.tasukeai_key.is_some()),
        ]},
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_lose_what_may_be_secret() {
        assert_eq!(shown("http://llm:4000/v1"), "http://llm:4000/v1");
        assert_eq!(shown("http://txtai:9670"), "http://txtai:9670");
        assert_eq!(
            shown("https://me:secret@llm.example/v1?key=abc#x"),
            "https://llm.example/v1?…"
        );
        assert_eq!(shown("secret"), "…");
        assert_eq!(shown("me:secret@llm/v1"), "…");
    }

    #[test]
    fn secrets_are_never_in_the_view() {
        let cfg = Config {
            listen: "0.0.0.0:1".into(),
            data_dir: "data".into(),
            api_key: "S3CRET-a".into(),
            embed_url: "http://u:S3CRET-b@llm/v1".into(),
            embed_model: "m".into(),
            embed_api_key: Some("S3CRET-c".into()),
            embed_batch: 64,
            edge_neighbours: 10,
            edge_min: 0.4,
            vector_backend: String::new(),
            vector_url: Some("http://txtai:9670?token=S3CRET-d".into()),
            graph_backend: String::new(),
            graph_url: None,
            ui_user: "me".into(),
            ui_password: Some("S3CRET-e".into()),
            hook_secret: Some("S3CRET-f".into()),
            tasukeai_url: None,
            tasukeai_key: Some("S3CRET-g".into()),
            tasukeai_jobs: None,
        };
        let v = view(
            &cfg,
            Some(("http://x:S3CRET-h@tasukeai", &["extract".into(), "ocr".into()])),
            true,
        );
        let text = v.to_string();
        assert!(!text.contains("S3CRET"), "{text}");
        let rows: Vec<&Value> = v
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|g| g["rows"].as_array().unwrap())
            .collect();
        let of = |name: &str| rows.iter().find(|r| r["var"] == name).unwrap()["value"].clone();
        assert_eq!(of("API_KEY"), true);
        assert_eq!(of("VECTOR_BACKEND"), "memory");
        assert_eq!(of("EDGE_MIN"), "0.4");
        assert_eq!(of("TASUKEAI_JOBS"), "extract, ocr");
        assert!(of("GRAPH_URL").is_null());
    }
}
