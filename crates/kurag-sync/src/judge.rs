//! A judge for borderline papers (`[source.papers.judge]`, docs/configuration.md "Web sources"): an LLM reads a
//! paper's title and abstract with a list of genres and their weights written by the user (`genres`, a file), puts
//! the paper in one genre and scores how useful it is, 1 to 10. Papers scoring at least `take` are fetched like the
//! others. The model is `[extract]`'s, on a machine leased from tasukeai (`[extract.lease]`, one slot, only when
//! there is a paper to judge) or `[extract] api_base`. Decisions are kept (`judged.json` of the source), so a paper
//! is judged once.

use std::cell::RefCell;
use std::collections::HashMap;

use serde_json::{Value, json};
use toml::Table;

use crate::extract::{JsonMode, Llm, Model, log};
use crate::lease;

#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    pub score: i64,
    pub genre: String,
    pub weight: String,
    pub reason: String,
}

pub trait Judge {
    fn judge(&self, title: &str, summary: &str) -> Result<Verdict, String>;
}

const SYSTEM: &str = "You judge research papers for a small lab that trains its own language models and reasoning \
models (above all their reasoning ability, and removing needless refusals), keeps a knowledge base for retrieval \
(RAG) and evaluates both. Put the paper in exactly one genre of the list and score how useful it is to the lab, 1 to \
10: mostly by the genre's weight (high: up to 10, mid: up to 7, low: up to 4, none: 1), then by how new, how sound \
and how directly usable it is. Answer with JSON only: {\"genre\": \"<genre as listed>\", \"weight\": \
\"high|mid|low|none\", \"score\": <1-10>, \"reason\": \"<one sentence>\"}.";

/// The JSON object in a model's answer (fences and text around it allowed).
pub fn parse(answer: &str) -> Result<Verdict, String> {
    let (a, b) = (answer.find('{'), answer.rfind('}'));
    let (Some(a), Some(b)) = (a, b) else {
        return Err(format!(
            "no JSON in the answer: {}",
            answer.chars().take(120).collect::<String>()
        ));
    };
    let v: Value = serde_json::from_str(&answer[a..=b]).map_err(|e| format!("answer: {e}"))?;
    let score = v["score"]
        .as_i64()
        .or_else(|| v["score"].as_f64().map(|f| f.round() as i64))
        .or_else(|| v["score"].as_str().and_then(|s| s.trim().parse().ok()))
        .ok_or("answer has no score")?;
    Ok(Verdict {
        score: score.clamp(1, 10),
        genre: v["genre"].as_str().unwrap_or("").to_string(),
        weight: v["weight"].as_str().unwrap_or("").to_string(),
        reason: v["reason"].as_str().unwrap_or("").to_string(),
    })
}

pub struct LlmJudge {
    genres: String,
    model: String,
    key: String,
    reasoning: Option<String>,
    bases: Vec<String>,
    lease_cfg: RefCell<Option<lease::LeaseCfg>>,
    leases: RefCell<Option<lease::Leases>>,
    llm: RefCell<Option<Llm>>,
}

impl LlmJudge {
    /// From `[source.papers.judge]` (genres: the file of genres and weights; model: else `[extract] model`) and
    /// `[extract]` (api_key_env, reasoning_effort, api_base, lease).
    pub fn from(t: &Table, extract: Option<&Table>, env: &HashMap<String, String>) -> Result<LlmJudge, String> {
        let path = t
            .get("genres")
            .and_then(toml::Value::as_str)
            .ok_or("[source.papers.judge] needs genres (a file)")?;
        let genres = std::fs::read_to_string(path).map_err(|e| format!("judge genres {path}: {e}"))?;
        let get = |k: &str| {
            extract
                .and_then(|x| x.get(k))
                .and_then(toml::Value::as_str)
                .map(String::from)
        };
        let model = t
            .get("model")
            .and_then(toml::Value::as_str)
            .map(String::from)
            .or_else(|| get("model"))
            .ok_or("the judge needs a model (model here or in [extract])")?;
        let key = get("api_key_env")
            .and_then(|k| env.get(&k).cloned())
            .unwrap_or_default();
        let reasoning = get("reasoning_effort");
        let bases: Vec<String> = match extract.and_then(|x| x.get("api_base")) {
            Some(toml::Value::String(s)) => vec![s.clone()],
            Some(toml::Value::Array(a)) => a.iter().filter_map(|b| b.as_str().map(String::from)).collect(),
            _ => Vec::new(),
        };
        let lease_cfg = match extract.and_then(|x| x.get("lease")).and_then(toml::Value::as_table) {
            Some(l) => {
                let mut c = lease::LeaseCfg::from(l, env)?;
                c.count = 1;
                Some(c)
            }
            None => None,
        };
        if bases.is_empty() && lease_cfg.is_none() {
            return Err("the judge needs [extract] api_base or [extract.lease]".into());
        }
        Ok(LlmJudge {
            genres,
            model,
            key,
            reasoning,
            bases,
            lease_cfg: RefCell::new(lease_cfg),
            leases: RefCell::new(None),
            llm: RefCell::new(None),
        })
    }

    /// The model, set up at the first paper: a leased machine when there is a lease config, else the first base.
    fn ready(&self) -> Result<(), String> {
        if self.llm.borrow().is_some() {
            return Ok(());
        }
        let base = if let Some(cfg) = self.lease_cfg.borrow_mut().take() {
            let l = lease::spread(cfg)?.ok_or("no machine is free for the judge")?;
            let e = l.endpoints().into_iter().next().ok_or("the lease has no endpoint")?;
            *self.leases.borrow_mut() = Some(l);
            e
        } else {
            self.bases.first().cloned().ok_or("no api_base")?
        };
        *self.llm.borrow_mut() =
            Some(Llm::new(&base, &self.model, &self.key, JsonMode::Object).reasoning(self.reasoning.clone()));
        Ok(())
    }
}

impl Judge for LlmJudge {
    fn judge(&self, title: &str, summary: &str) -> Result<Verdict, String> {
        self.ready()?;
        if self.leases.borrow().as_ref().is_some_and(|l| l.endpoints().is_empty()) {
            return Err("the leased machine was taken back".into());
        }
        let user = format!(
            "Genres and weights:\n{}\n\nTitle: {title}\n\nAbstract: {summary}",
            self.genres.trim()
        );
        let answer = self
            .llm
            .borrow()
            .as_ref()
            .unwrap()
            .chat(SYSTEM, &user, 0.0)
            .map_err(|e| e.to_string())?;
        parse(&answer)
    }
}

impl Drop for LlmJudge {
    fn drop(&mut self) {
        if self.leases.borrow().is_some() {
            log("judge: lease given back");
        }
    }
}

/// Kept decisions: arXiv id -> {score, genre, weight, reason, at}.
pub fn load(path: &std::path::Path) -> serde_json::Map<String, Value> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn record(v: &Verdict, at: f64) -> Value {
    json!({"score": v.score, "genre": v.genre, "weight": v.weight, "reason": v.reason, "at": at})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers() {
        let v = parse("```json\n{\"genre\": \"1. LLM\", \"weight\": \"high\", \"score\": 8, \"reason\": \"r\"}\n```")
            .unwrap();
        assert_eq!((v.score, v.genre.as_str(), v.weight.as_str()), (8, "1. LLM", "high"));
        assert_eq!(parse("{\"score\": \"7\"}").unwrap().score, 7);
        assert_eq!(parse("{\"score\": 12.4}").unwrap().score, 10);
        assert!(parse("no json").is_err() && parse("{\"genre\": \"x\"}").is_err());
    }
}
