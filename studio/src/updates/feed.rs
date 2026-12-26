//! Public release metadata is data, never an executable path or command.
//! Construct asset URLs from the trusted repository and a parsed version.
use recordbyme::{
    bundle::{VERSION, checksum},
    http,
};
use semver::Version;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

type Result<T> = std::result::Result<T, String>;
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
pub const PAGE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
const LIMIT: u64 = 550_000_000;
#[derive(Clone, Debug)]
pub struct Release {
    pub version: Version,
    pub tag: String,
    pub name: String,
    pub size: u64,
    pub digest: String,
    pub notes: String,
}

fn parse_release(value: &Value, running: &Version, previews: bool) -> Option<Release> {
    if value["draft"].as_bool()? {
        return None;
    }
    let tag = value["tag_name"].as_str()?;
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()?;
    if !version.cmp_precedence(running).is_gt()
        || (!previews && (value["prerelease"].as_bool()? || !version.pre.is_empty()))
        || tag.len() > 104
        || !version.build.is_empty()
    {
        return None;
    }
    // Prefer the new package. During the transition some releases use the old name.
    let assets = value["assets"].as_array()?;
    let (name, asset) = ["RESProducer", "RecordByMe"]
        .into_iter()
        .find_map(|brand| {
            let name = format!("{brand}-{version}-windows-x64.exe");
            let asset = assets
                .iter()
                .find(|a| a["name"] == name && a["state"] == "uploaded")?;
            Some((name, asset))
        })?;
    let size = asset["size"].as_u64()?;
    let sha = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    if sha.len() != 64
        || !sha.bytes().all(|v| v.is_ascii_hexdigit())
        || !(1..=LIMIT).contains(&size)
        || asset["browser_download_url"] != format!("{PAGE}/download/{tag}/{name}")
    {
        return None;
    }
    Some(Release {
        version,
        tag: tag.to_owned(),
        name,
        size,
        digest: sha.to_ascii_lowercase(),
        notes: value["body"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(1200)
            .collect(),
    })
}
fn releases(data: &Value, previews: bool) -> Result<Vec<Release>> {
    let current = Version::parse(VERSION).map_err(|e| e.to_string())?;
    let mut releases = data
        .as_array()
        .ok_or("Unexpected update response.")?
        .iter()
        .filter_map(|v| parse_release(v, &current, previews))
        .collect::<Vec<_>>();
    releases.sort_by(|a, b| b.version.cmp_precedence(&a.version));
    Ok(releases)
}

#[derive(Debug)]
pub struct Notice {
    pub id: String,
    pub title: String,
    pub body: String,
    pub max_impressions: Option<u8>,
}
fn notices(data: &Value, editor: bool, now: OffsetDateTime) -> Vec<Notice> {
    let Ok(running) = Version::parse(VERSION) else {
        return vec![];
    };
    let mut entries: Vec<_> = data["announcements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| {
            let id = n["id"].as_str()?.trim();
            let title = n["title"].as_str()?.trim();
            let body = n["body"].as_str()?.trim();
            let max_impressions = match n.get("maxImpressions") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_u64().filter(|n| (1..=100).contains(n))? as u8),
            };
            let audience = n.get("audience").map_or(Some("all"), Value::as_str)?;
            if id.is_empty()
                || id.len() > 128
                || title.is_empty()
                || body.is_empty()
                || !(audience == "all" || (editor && audience == "editor"))
            {
                return None;
            }
            for (key, lower) in [("minVersion", true), ("maxVersion", false)] {
                if let Some(s) = n[key].as_str() {
                    let v = Version::parse(s.strip_prefix('v').unwrap_or(s)).ok()?;
                    if (lower && running < v) || (!lower && running > v) {
                        return None;
                    }
                }
            }
            for (key, lower) in [("startsAt", true), ("endsAt", false)] {
                if let Some(s) = n[key].as_str() {
                    let t = OffsetDateTime::parse(s, &Rfc3339).ok()?;
                    if (lower && now < t) || (!lower && now >= t) {
                        return None;
                    }
                }
            }
            Some((
                n["priority"].as_i64().unwrap_or(0),
                Notice {
                    id: id.into(),
                    max_impressions,
                    title: title.chars().take(140).collect(),
                    body: body.chars().take(1600).collect(),
                },
            ))
        })
        .collect();
    entries.sort_by_key(|(priority, _)| std::cmp::Reverse(*priority));
    entries.into_iter().take(12).map(|(_, item)| item).collect()
}

pub struct Catalog {
    pub releases: Vec<Release>,
    pub notices: Vec<Notice>,
}
fn json(url: &str, limit: u64, check: &impl Fn() -> Result<()>) -> Result<Value> {
    let mut bytes = Vec::new();
    check()?;
    http::get(url, limit, |chunk| {
        check()?;
        bytes.extend_from_slice(chunk);
        Ok(())
    })?;
    serde_json::from_slice(&bytes).map_err(|_| "Unexpected update response.".into())
}
pub fn check(previews: bool, editor: bool, check: impl Fn() -> Result<()>) -> Result<Catalog> {
    let repo = REPOSITORY
        .strip_prefix("https://github.com/")
        .ok_or("Invalid GitHub repository.")?;
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=50");
    let released = json(&url, 4_000_000, &check)?;
    let releases = releases(&released, previews)?;
    let notices = if std::env::var("RES_PRODUCER_ANNOUNCEMENTS_URL")
        .is_ok_and(|v| v.eq_ignore_ascii_case("off"))
    {
        vec![]
    } else {
        let url = format!("https://raw.githubusercontent.com/{repo}/HEAD/announcements.json");
        json(&url, 1_000_000, &check)
            .map(|data| notices(&data, editor, OffsetDateTime::now_utc()))
            .unwrap_or_default()
    };
    check()?;
    Ok(Catalog { releases, notices })
}

impl Release {
    pub fn download(
        &self,
        root: &Path,
        mut progress: impl FnMut(u64) -> Result<()>,
    ) -> Result<PathBuf> {
        let dir = root.join("Updates");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let dest = dir.join(&self.name);
        progress(0)?;
        if dest.try_exists().map_err(|e| e.to_string())? {
            if fs::symlink_metadata(&dest).is_ok_and(|m| m.is_file() && m.len() == self.size)
                && checksum(&dest).is_ok_and(|s| s == self.digest)
            {
                return Ok(dest);
            }
            return Err("A different file already exists in the updates folder.".into());
        }
        let tmp = tempfile::tempdir_in(&dir).map_err(|e| e.to_string())?;
        let part = tmp.path().join("installer.part");
        let url = format!("{PAGE}/download/{}/{}", self.tag, self.name);
        http::verified(&url, &part, &self.digest, self.size, &mut progress)?;
        if part.metadata().map_err(|e| e.to_string())?.len() != self.size {
            return Err("Incomplete installer.".into());
        }
        progress(self.size)?;
        tempfile::TempPath::try_from_path(part)
            .map_err(|e| e.to_string())?
            .persist_noclobber(&dest)
            .map_err(|e| e.error.to_string())?;
        Ok(dest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn release(version: &str, preview: bool) -> Value {
        let name = format!("RecordByMe-{version}-windows-x64.exe");
        json!({"tag_name":format!("v{version}"),"draft":false,"prerelease":preview,
            "assets":[{"name":name,"state":"uploaded","size":12,"digest":format!("sha256:{}","a".repeat(64)),
            "browser_download_url":format!("{PAGE}/download/v{version}/{name}")}]})
    }

    #[test]
    fn prefers_res_producer_but_accepts_earlier_release_names() {
        let mut item = release("9.0.0", false);
        let current = Version::parse("2.0.0").unwrap();
        assert!(
            parse_release(&item, &current, false)
                .unwrap()
                .name
                .starts_with("RecordByMe-")
        );
        let mut new = item["assets"][0].clone();
        new["name"] = json!("RESProducer-9.0.0-windows-x64.exe");
        // Exercise the canonical download URL independently of the parser.
        new["browser_download_url"] = json!(
            "https://github.com/cplymill/RES-Producer/releases/download/v9.0.0/RESProducer-9.0.0-windows-x64.exe"
        );
        item["assets"].as_array_mut().unwrap().push(new);
        assert_eq!(
            parse_release(&item, &current, false).unwrap().name,
            "RESProducer-9.0.0-windows-x64.exe"
        );
        item["assets"][1]["browser_download_url"] = json!("https://example.org/forged.exe");
        assert!(parse_release(&item, &current, false).is_none());
    }

    #[test]
    fn release_selection_filters_older_wrong_platform_and_unverified_packages() {
        let stable = release("9.1.0", false);
        let preview = release("9.2.0-preview.3", true);
        let list = json!([
            release("0.1.2", false),
            stable,
            preview,
            release(VERSION, true)
        ]);
        let selected = releases(&list, false).unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].version.to_string(), "9.1.0");
        let selected = releases(&list, true).unwrap();
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0].tag, "v9.2.0-preview.3");
        let running = Version::parse("9.1.0-preview.2").unwrap();
        assert!(parse_release(&stable, &running, false).is_some());
        for (key, value) in [
            (
                "browser_download_url",
                json!("https://example.org/malicious.exe"),
            ),
            ("name", json!("mac-arm64.dmg")),
            ("digest", json!("sha256:no")),
            ("state", json!("new")),
            ("size", json!(LIMIT + 1)),
        ] {
            let mut bad = stable.clone();
            bad["assets"][0][key] = value;
            assert!(parse_release(&bad, &running, true).is_none(), "{key}");
        }
        for (key, value) in [
            ("draft", json!(true)),
            ("tag_name", json!("v9.0.1/variant")),
            ("tag_name", json!("9.1.0+custom")),
        ] {
            let mut bad = stable.clone();
            bad[key] = value;
            assert!(parse_release(&bad, &running, true).is_none(), "{key}");
        }
        let hidden = release("9.3.0-preview.1", false);
        assert!(parse_release(&hidden, &running, false).is_none());
    }
    #[test]
    fn announcements_match_dates_versions_audiences_and_priority() {
        let now = OffsetDateTime::parse("2026-01-02T10:05:00Z", &Rfc3339).unwrap();
        let data = json!({"announcements":[
            {"id":"one","title":"title","body":"all","startsAt":"2026-01-01T00:00:00Z"},
            {"id":"two","title":"title","body":"editor","audience":"editor","priority":10},
            {"id":"old","title":"title","body":"expired","endsAt":"2026-01-01T00:00:00Z"},
            {"id":"future","title":"title","body":"wait","minVersion":"99.0.0"},
            {"id":"bad","title":"title","body":"invalid","startsAt":"yesterday"},
            {"id":"hidden","title":"title","body":"unknown","audience":"other"},
            {"id":"disabled","title":"title","body":"off","maxImpressions":0},
            {"id":"malformed","title":"title","body":"bad limit","maxImpressions":"0"}
        ]});
        let a = notices(&data, false, now);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].id, "one");
        let b = notices(&data, true, now);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].id, "two");
    }
    #[test]
    fn update_cache_is_verified_and_never_overwrites_an_existing_installer() {
        let temp = tempfile::tempdir().unwrap();
        let mut r = releases(&json!([release("9.2.0", false)]), false)
            .unwrap()
            .remove(0);
        let dir = temp.path().join("Updates");
        let path = dir.join(&r.name);
        let cancel = r.download(temp.path(), |_| Err("Cancelled.".into()));
        assert_eq!(cancel.unwrap_err(), "Cancelled.");
        assert!(!path.exists());
        fs::write(&path, b"sample bytes").unwrap();
        assert!(r.download(temp.path(), |_| Ok(())).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"sample bytes");
        r.digest = checksum(&path).unwrap();
        assert_eq!(r.download(temp.path(), |_| Ok(())).unwrap(), path);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    }
}
