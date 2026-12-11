//! Which files searches use: every `/search` counts, per namespace and file (`<source>:<path>`, a chunk id up to
//! its first `#`), how often the file's chunks were returned and when last. The counts gather in memory and go to
//! the namespace's `hits` table once a minute (and when the server stops), so a search does not write. `/unused`
//! lists the files never returned since a date: candidates to drop as shelves grow. A search sent with
//! `count: false` (an evaluation, a recall measurement) is not counted. `meta.hits_since` is when counting began.

use std::collections::HashMap;
use std::sync::Mutex;

use rusqlite::{Connection, params};

use crate::store::Store;

pub const SCHEMA: &str = "
create table if not exists hits(file text primary key, n integer not null, last real not null) without rowid;
";

/// The file of a chunk or section id: `<source>:<path>`.
pub fn file_of(id: &str) -> &str {
    id.split_once('#').map_or(id, |(f, _)| f)
}

/// A namespace's counts: file -> (times returned, last time).
pub type Files = HashMap<String, (i64, f64)>;

/// Counts not yet written, per namespace.
#[derive(Default)]
pub struct Usage {
    pending: Mutex<HashMap<String, Files>>,
}

impl Usage {
    /// Count the files of these (namespace, chunk id) hits once each, at `now` (seconds).
    pub fn count<'a>(&self, hits: impl IntoIterator<Item = (&'a str, &'a str)>, now: f64) {
        let mut seen: Vec<(&str, &str)> = Vec::new();
        for (ns, id) in hits {
            let f = file_of(id);
            if !seen.contains(&(ns, f)) {
                seen.push((ns, f));
            }
        }
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        for (ns, f) in seen {
            let e = p
                .entry(ns.to_string())
                .or_default()
                .entry(f.to_string())
                .or_insert((0, now));
            e.0 += 1;
            e.1 = e.1.max(now);
        }
    }

    /// Write what was counted to the namespaces' tables; a namespace gone since is skipped. Returns the files written.
    pub fn flush(&self, store: &Store) -> usize {
        let taken = std::mem::take(&mut *self.pending.lock().unwrap_or_else(|e| e.into_inner()));
        let mut written = 0;
        for (name, files) in taken {
            let Ok(Some(ns)) = store.get(&name, false) else {
                continue;
            };
            let inner = ns.lock();
            match record(&inner.db, &files) {
                Ok(()) => written += files.len(),
                Err(e) => eprintln!("kurag: counting hits in {name}: {e}"),
            }
        }
        written
    }
}

/// Add counts to the table in one transaction; the first ever also sets `meta.hits_since`.
pub fn record(db: &Connection, files: &Files) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    let first = files.values().map(|v| v.1).fold(f64::INFINITY, f64::min);
    if first.is_finite() {
        tx.execute(
            "insert or ignore into meta(key, value) values ('hits_since', ?1)",
            [first.to_string()],
        )?;
    }
    {
        let mut up = tx.prepare_cached(
            "insert into hits(file, n, last) values (?1, ?2, ?3)
             on conflict(file) do update set n = n + excluded.n, last = max(last, excluded.last)",
        )?;
        for (f, (n, last)) in files {
            up.execute(params![f, n, last])?;
        }
    }
    tx.commit()
}

/// When counting began in this namespace (seconds), if it has.
pub fn since(db: &Connection) -> rusqlite::Result<Option<f64>> {
    use rusqlite::OptionalExtension;
    Ok(db
        .query_row("select value from meta where key = 'hits_since'", [], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
        .and_then(|v| v.parse().ok()))
}

/// One source's files and those not returned since `cutoff`: (source, files, [(file, times, last or none)]), the
/// files never returned first, then the longest unreturned.
pub type Unused = (String, i64, Vec<(String, i64, Option<f64>)>);

/// Per source (or only `source`), the files of the namespace's chunks not returned by a search since `cutoff`
/// (seconds).
pub fn unused(db: &Connection, cutoff: f64, source: Option<&str>) -> rusqlite::Result<Vec<Unused>> {
    let mut by_source: Vec<Unused> = Vec::new();
    // one source's chunks are the ids from "<source>:" up to "<source>;" (the next character)
    let (lo, hi) = match source {
        Some(s) => (Some(format!("{s}:")), Some(format!("{s};"))),
        None => (None, None),
    };
    let mut st = db.prepare(
        "with files as (select distinct case when instr(section, '#') > 0
                          then substr(section, 1, instr(section, '#') - 1) else section end file from chunks
                        where ?1 is null or (id >= ?1 and id < ?2))
         select f.file, coalesce(h.n, 0), h.last from files f left join hits h on h.file = f.file
         order by f.file",
    )?;
    let rows = st.query_map(params![lo, hi], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<f64>>(2)?))
    })?;
    for row in rows {
        let (file, n, last) = row?;
        let source = file.split_once(':').map_or("", |(s, _)| s).to_string();
        let i = match by_source.iter().position(|s| s.0 == source) {
            Some(i) => i,
            None => {
                by_source.push((source, 0, Vec::new()));
                by_source.len() - 1
            }
        };
        by_source[i].1 += 1;
        if last.is_none_or(|l| l < cutoff) {
            by_source[i].2.push((file, n, last));
        }
    }
    for s in &mut by_source {
        s.2.sort_by(|a, b| a.2.unwrap_or(0.0).total_cmp(&b.2.unwrap_or(0.0)).then(a.0.cmp(&b.0)));
    }
    Ok(by_source)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "create table meta(key text primary key, value text not null);
             create table chunks(vid integer primary key, id text unique not null, section text not null);",
        )
        .unwrap();
        db.execute_batch(SCHEMA).unwrap();
        for id in ["b:a.md#H#0", "b:a.md#H#1", "b:c.md#0", "w:https://x.org/p#0"] {
            let section = id.rsplit_once('#').unwrap().0;
            db.execute("insert into chunks(id, section) values (?1, ?2)", [id, section])
                .unwrap();
        }
        db
    }

    #[test]
    fn a_file_counts_once_per_search_and_adds_up() {
        let u = Usage::default();
        u.count(
            [("ns", "b:a.md#H#0"), ("ns", "b:a.md#H#1"), ("other", "b:a.md#H#0")],
            100.0,
        );
        u.count([("ns", "b:a.md#H#0")], 200.0);
        let p = u.pending.lock().unwrap();
        assert_eq!(p["ns"]["b:a.md"], (2, 200.0));
        assert_eq!(p["other"]["b:a.md"], (1, 100.0));
        let db = db();
        record(&db, &p["ns"]).unwrap();
        record(&db, &HashMap::from([("b:a.md".to_string(), (1, 150.0))])).unwrap();
        let (n, last): (i64, f64) = db
            .query_row("select n, last from hits where file = 'b:a.md'", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((n, last), (3, 200.0));
        // counting began with the first search written, not the later one
        assert_eq!(since(&db).unwrap(), Some(200.0));
    }

    #[test]
    fn files_not_returned_since_a_date_per_source() {
        let db = db();
        assert_eq!(since(&db).unwrap(), None);
        record(
            &db,
            &HashMap::from([("b:a.md".to_string(), (4, 500.0)), ("b:c.md".to_string(), (1, 50.0))]),
        )
        .unwrap();
        let u = unused(&db, 100.0, None).unwrap();
        assert_eq!(u.len(), 2);
        assert_eq!((u[0].0.as_str(), u[0].1), ("b", 2));
        assert_eq!(u[0].2, [("b:c.md".to_string(), 1, Some(50.0))]);
        // a web page's file is its URL; never returned
        assert_eq!(u[1].2, [("w:https://x.org/p".to_string(), 0, None)]);
        let only = unused(&db, 100.0, Some("w")).unwrap();
        assert_eq!((only.len(), only[0].0.as_str()), (1, "w"));
    }
}
