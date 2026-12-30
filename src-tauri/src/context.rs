use crate::state::{
    CloudProvider, ContextPack, ContextPreview, LlmDestination, ModelMode, MountedContext,
    MountedContextMeta, SaveContextPackInput, Settings,
};
use chrono::Utc;
use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

pub(crate) mod linked;

pub const CONTEXT_TOKEN_BUDGET: usize = 4_000;
const MAX_RAW_BYTES: usize = 200_000;
const MAX_TITLE_CHARS: usize = 120;
const MAX_SOURCE_CHARS: usize = 120;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveContextPackResult {
    pub packs: Vec<ContextPack>,
    pub pack: ContextPack,
}

pub fn context_packs_path(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app
        .path()
        .app_data_dir()
        .map_err(|err| format!("Failed to resolve app data directory: {err}"))?;
    fs::create_dir_all(&base)
        .map_err(|err| format!("Failed to create app data directory: {err}"))?;
    Ok(base.join("context_packs.json"))
}

pub(crate) fn atomic_write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("Invalid target path: {}", path.display()))?;
    let tmp_name = format!(
        ".{}.{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("context_packs"),
        Uuid::new_v4()
    );
    let tmp = parent.join(tmp_name);

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    let mut file = opts
        .open(&tmp)
        .map_err(|e| format!("Failed to create temp file for {}: {e}", path.display()))?;
    if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(format!("Write failed for {}: {e}", path.display()));
    }
    drop(file);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }

    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Rename failed for {}: {e}", path.display()));
    }
    Ok(())
}

fn is_cjk_like(ch: char) -> bool {
    matches!(
        ch as u32,
        0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0xAC00..=0xD7AF
    )
}

pub fn estimate_tokens(text: &str) -> usize {
    let mut cjk_count = 0usize;
    let mut other_count = 0usize;
    for ch in text.chars() {
        if is_cjk_like(ch) {
            cjk_count += 1;
        } else if !ch.is_whitespace() {
            other_count += 1;
        }
    }
    cjk_count + other_count.div_ceil(4)
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn is_token_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | '+' | '/')
}

fn redact_prefixed_tokens(input: &str) -> (String, usize) {
    const PREFIXES: &[(&str, usize, &str)] = &[
        ("sk-", 12, "[REDACTED_API_KEY]"),
        ("ghp_", 20, "[REDACTED_TOKEN]"),
        ("gho_", 20, "[REDACTED_TOKEN]"),
        ("ghs_", 20, "[REDACTED_TOKEN]"),
        ("glpat-", 16, "[REDACTED_TOKEN]"),
        ("xoxb-", 12, "[REDACTED_TOKEN]"),
        ("xoxp-", 12, "[REDACTED_TOKEN]"),
        ("AIza", 30, "[REDACTED_API_KEY]"),
        ("AKIA", 16, "[REDACTED_API_KEY]"),
    ];
    let mut out = String::with_capacity(input.len());
    let mut count = 0usize;
    let mut idx = 0usize;
    let bytes = input.as_bytes();
    while idx < input.len() {
        let prev_ok = idx == 0
            || !input[..idx]
                .chars()
                .next_back()
                .is_some_and(is_ident_char);
        let mut matched = false;
        if prev_ok {
            for (prefix, min_tail, replacement) in PREFIXES {
                if bytes[idx..].starts_with(prefix.as_bytes()) {
                    let tail_start = idx + prefix.len();
                    let mut end = tail_start;
                    while end < input.len() {
                        let ch = input[end..].chars().next().unwrap();
                        if is_token_char(ch) {
                            end += ch.len_utf8();
                        } else {
                            break;
                        }
                    }
                    let tail = &input[tail_start..end];
                    if tail.len() >= *min_tail && !tail.contains("[REDACTED_") {
                        out.push_str(replacement);
                        count += 1;
                        idx = end;
                        matched = true;
                        break;
                    }
                }
            }
        }
        if !matched {
            let ch = input[idx..].chars().next().unwrap();
            out.push(ch);
            idx += ch.len_utf8();
        }
    }
    (out, count)
}

fn match_key_at(line: &str, pos: usize) -> Option<&'static str> {
    const KEYS: &[&str] = &[
        "client_secret",
        "access_token",
        "refresh_token",
        "auth_token",
        "password",
        "api_key",
        "api-key",
        "apikey",
        "passwd",
        "secret",
        "bearer",
        "token",
        "pwd",
    ];
    let prev_ok = pos == 0
        || !line[..pos]
            .chars()
            .next_back()
            .is_some_and(is_ident_char);
    if !prev_ok {
        return None;
    }
    let slice = &line[pos..];
    for key in KEYS {
        if slice.len() >= key.len() && slice.is_char_boundary(key.len()) {
            let cand = &slice[..key.len()];
            if cand.eq_ignore_ascii_case(key) {
                return Some(key);
            }
        }
    }
    None
}

fn is_already_redacted(val: &str) -> bool {
    val.starts_with("[REDACTED_") && val.contains(']')
}

fn redacted_placeholder_len(val: &str) -> Option<usize> {
    if val.starts_with("[REDACTED_") {
        val.find(']').map(|i| i + 1)
    } else {
        None
    }
}

fn scan_quoted_value(rest: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    for (idx, ch) in rest.char_indices().skip(1) {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == quote {
            return Some(idx);
        }
    }
    None
}

fn redact_key_values_in_line(line: &str) -> (String, usize) {
    let mut out = String::with_capacity(line.len());
    let mut count = 0usize;
    let mut idx = 0usize;

    while idx < line.len() {
        if let Some(key) = match_key_at(line, idx) {
            let after_key = idx + key.len();
            let rest = &line[after_key..];

            if key == "bearer" {
                let ws_len = rest.len() - rest.trim_start_matches([' ', '\t']).len();
                let next_ok = rest.as_bytes().get(ws_len).is_some();
                if ws_len > 0 && next_ok {
                    let val = &rest[ws_len..];
                    if let Some(skip_len) = redacted_placeholder_len(val) {
                        out.push_str(&line[idx..after_key + ws_len + skip_len]);
                        idx = after_key + ws_len + skip_len;
                        continue;
                    }
                    let val_end = val
                        .char_indices()
                        .find(|(_, c)| !is_token_char(*c))
                        .map(|(i, _)| i)
                        .unwrap_or(val.len());
                    let token_str = &val[..val_end];
                    if token_str.len() >= 8 && !is_already_redacted(token_str) {
                        out.push_str(&line[idx..after_key + ws_len]);
                        out.push_str("[REDACTED_TOKEN]");
                        count += 1;
                        idx = after_key + ws_len + val_end;
                        continue;
                    }
                }
            } else {
                // Allow an optional closing quote wrapping JSON keys like "api_key": "..."
                let mut sep_cursor = after_key;
                if let Some(first_ch) = line[sep_cursor..].chars().next() {
                    if (first_ch == '"' || first_ch == '\'')
                        && idx > 0
                        && line[..idx].chars().next_back() == Some(first_ch)
                    {
                        sep_cursor += first_ch.len_utf8();
                    }
                }
                let trimmed = line[sep_cursor..].trim_start_matches([' ', '\t']);
                sep_cursor += line[sep_cursor..].len() - trimmed.len();
                let sep = trimmed.chars().next();
                if matches!(sep, Some(':') | Some('=')) {
                    let after_sep = sep_cursor + 1;
                    let val_ws = line[after_sep..].len()
                        - line[after_sep..].trim_start_matches([' ', '\t']).len();
                    let val_start = after_sep + val_ws;
                    let val = &line[val_start..];
                    if let Some(first_val_ch) = val.chars().next() {
                        if first_val_ch == '"' || first_val_ch == '\'' {
                            if let Some(close_rel) = scan_quoted_value(val, first_val_ch) {
                                let inner = &val[1..close_rel];
                                if inner.len() >= 4 && !is_already_redacted(inner) {
                                    out.push_str(&line[idx..val_start]);
                                    out.push(first_val_ch);
                                    out.push_str("[REDACTED_SECRET]");
                                    out.push(first_val_ch);
                                    count += 1;
                                    idx = val_start + close_rel + 1;
                                    continue;
                                }
                            }
                        } else {
                            if let Some(skip_len) = redacted_placeholder_len(val) {
                                out.push_str(&line[idx..val_start + skip_len]);
                                idx = val_start + skip_len;
                                continue;
                            }
                            let val_end = val
                                .char_indices()
                                .find(|(_, c)| {
                                    c.is_whitespace() || matches!(c, ',' | ';' | '}' | ')' | ']')
                                })
                                .map(|(i, _)| i)
                                .unwrap_or(val.len());
                            let raw_val = &val[..val_end];
                            if raw_val.len() >= 4 && !is_already_redacted(raw_val) {
                                out.push_str(&line[idx..val_start]);
                                out.push_str("[REDACTED_SECRET]");
                                count += 1;
                                idx = val_start + val_end;
                                continue;
                            }
                        }
                    }
                }
            }
        }

        let ch = line[idx..].chars().next().unwrap();
        out.push(ch);
        idx += ch.len_utf8();
    }

    (out, count)
}

pub fn redact_secrets(input: &str) -> (String, usize) {
    let (step1, c1) = redact_prefixed_tokens(input);
    let mut out = String::with_capacity(step1.len());
    let mut c2 = 0usize;
    for line in step1.split_inclusive('\n') {
        let (body, ending) = match line.strip_suffix('\n') {
            Some(b) => (b, "\n"),
            None => (line, ""),
        };
        let (redacted_line, line_count) = redact_key_values_in_line(body);
        out.push_str(&redacted_line);
        out.push_str(ending);
        c2 += line_count;
    }
    (out, c1 + c2)
}

pub fn preview_content(raw: &str) -> Result<ContextPreview, String> {
    if raw.len() > MAX_RAW_BYTES {
        return Err("Context content is too large (max 200 KB).".into());
    }
    let (redacted_content, redacted_count) = redact_secrets(raw.trim());
    let estimated_tokens = estimate_tokens(&redacted_content);
    let over_budget = estimated_tokens > CONTEXT_TOKEN_BUDGET;
    Ok(ContextPreview {
        redacted_content,
        redacted_count,
        estimated_tokens,
        budget: CONTEXT_TOKEN_BUDGET,
        over_budget,
    })
}

fn provider_display_name(provider: &CloudProvider, is_cloud: bool) -> &'static str {
    if !is_cloud {
        return "Local";
    }
    provider.display_name()
}

fn make_destination(
    is_cloud: bool,
    provider: String,
    endpoint: String,
    model: String,
    provider_name: &str,
    configured: bool,
) -> LlmDestination {
    let clean_endpoint = endpoint.trim().trim_end_matches('/').to_string();
    let clean_model = model.trim().to_string();
    let key = if is_cloud {
        format!("cloud|{provider}|{clean_endpoint}|{clean_model}")
    } else {
        format!("local|{clean_endpoint}|{clean_model}")
    };
    let label = if clean_model.is_empty() {
        format!("{provider_name} ({clean_endpoint})")
    } else {
        format!("{provider_name} ({clean_model})")
    };
    LlmDestination {
        is_cloud,
        provider,
        endpoint: clean_endpoint,
        model: clean_model,
        label,
        key,
        configured,
    }
}

pub fn current_llm_destination(settings: &Settings) -> LlmDestination {
    if let Ok((endpoint, model, provider, is_cloud, _provider_label)) =
        crate::ai::active_llm_target(settings)
    {
        let prov_id = if is_cloud {
            provider.as_str().to_string()
        } else {
            "local".to_string()
        };
        let prov_name = provider_display_name(&provider, is_cloud);
        return make_destination(is_cloud, prov_id, endpoint, model, prov_name, true);
    }
    match settings.model_mode {
        ModelMode::Local => make_destination(
            false,
            "local".to_string(),
            settings.local_llm_url.clone(),
            settings.local_llm_model.clone(),
            "Local",
            false,
        ),
        ModelMode::Cloud | ModelMode::Hybrid => {
            let raw_url = match settings.cloud_provider {
                CloudProvider::Custom => settings.cloud_custom_url.clone(),
                _ => settings.cloud_provider.default_url().to_string(),
            };
            let prov_name = provider_display_name(&settings.cloud_provider, true);
            make_destination(
                true,
                settings.cloud_provider.as_str().to_string(),
                raw_url,
                settings.cloud_model.clone(),
                prov_name,
                false,
            )
        }
    }
}

impl Settings {
    pub(crate) fn reuse_manual_mount(&self, pack: &ContextPack, destination: &LlmDestination, auto: bool) -> bool {
        self.remember_manual_mount && self.cloud_disclosure_accepted && !auto
            && destination.is_cloud && destination.configured
            && self.manual_approval.as_ref().is_some_and(|grant| {
                grant.pack_id == pack.id && grant.updated_at == pack.updated_at
                    && grant.destination_key == destination.key
            })
    }
}

impl crate::state::RuntimeInner {
    pub fn detach_context(&mut self) -> Option<MountedContext> {
        self.clear_automatic();
        let mounted = self.mounted_context.take()?;
        if let Some(request) = mounted.in_flight.upgrade() {
            request.cancel();
        }
        Some(mounted)
    }

    pub fn context_source_changed(&mut self, id: &str, updated: Option<&ContextPack>) -> bool {
        let Some(mounted) = self.mounted_context.as_ref() else { return false };
        if mounted.pack_id != id && !mounted.source_ids.iter().any(|source| source == id) {
            return false;
        }
        // Only direct mounts follow an edit. A reviewed set loses the changed
        // pack and its cloud consent, but keeps independent approved material.
        let Some(mut mounted) = self.detach_context() else { return false };
        if !id.contains(':') && mounted.parts.iter().any(|p| p.id == id) {
            mounted.parts.retain(|p| p.id != id);
            let keep = mounted.parts.iter().map(|p| crate::meeting::Attachment {
                id: p.id.clone(), updated_at: p.updated_at.clone(),
            }).collect();
            if let Ok(Some(mut next)) = crate::meeting::assemble(keep, &mounted.parts, mounted.allow_auto_answer, None) {
                next.source_ids.extend(mounted.source_ids.into_iter().filter(|id| id.starts_with("review:")));
                self.mounted_context = Some(next);
            }
        } else if let Some(pack) = updated.filter(|p| mounted.source_ids.is_empty() && !p.over_budget) {
            mounted.pack_updated_at = pack.updated_at.clone();
            mounted.title = pack.title.clone();
            mounted.source_label = pack.source_label.clone();
            mounted.content = pack.content.clone();
            mounted.estimated_tokens = pack.estimated_tokens;
            mounted.redacted_count = pack.redacted_count;
            mounted.cloud_consent_destination = None;
            mounted.in_flight = Default::default();
            self.mounted_context = Some(mounted);
        }
        true
    }
}

pub fn build_mounted_meta(
    mounted: Option<&MountedContext>,
    settings: &Settings,
) -> Option<MountedContextMeta> {
    let m = mounted?;
    let dest = current_llm_destination(settings);
    let cloud_consent_granted =
        !dest.is_cloud || m.cloud_consent_destination.as_deref() == Some(dest.key.as_str());
    Some(MountedContextMeta {
        pack_id: m.pack_id.clone(),
        pack_updated_at: m.pack_updated_at.clone(),
        title: m.title.clone(),
        source_label: m.source_label.clone(),
        estimated_tokens: m.estimated_tokens,
        redacted_count: m.redacted_count,
        allow_auto_answer: m.allow_auto_answer,
        cloud_consent_required: dest.is_cloud,
        cloud_consent_granted,
        destination_label: dest.label.clone(),
        destination: dest,
    })
}

// The library owns the redacted revisions. Series references never copy text into an archive.
#[derive(Debug, Serialize, serde::Deserialize)]
struct StoredPack {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<linked::Source>,
    #[serde(flatten)]
    pack: ContextPack,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pins: std::collections::BTreeMap<Uuid, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    retained: Vec<ContextPack>,
}

fn load_packs_from_path(path: &Path) -> Result<Vec<StoredPack>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path).map_err(|err| {
        format!(
            "Failed to read context pack library ({}): {err}. Existing file was left untouched.",
            path.display()
        )
    })?;
    serde_json::from_str::<Vec<StoredPack>>(&raw).map_err(|err| {
        format!(
            "Context pack library is corrupted ({}): {err}. Existing file was left untouched.",
            path.display()
        )
    })
}

fn save_packs_to_path(path: &Path, packs: &[StoredPack]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(packs).map_err(|e| e.to_string())?;
    atomic_write_private(path, json.as_bytes())
}

pub fn load_packs(app: &AppHandle) -> Result<Vec<ContextPack>, String> {
    meeting_packs(&context_packs_path(app)?, None, &[])
}

pub fn meeting_packs(path: &Path, series: Option<Uuid>, recurring: &[String]) -> Result<Vec<ContextPack>, String> {
    let library = load_packs_from_path(path)?;
    for id in recurring {
        let series = series.ok_or("stale")?;
        let p = library.iter().find(|p| &p.pack.id == id).ok_or("stale")?;
        if p.pins.get(&series) != Some(&p.pack.updated_at) || !p.available() {
            return Err("stale".into());
        }
    }
    Ok(library.into_iter().filter(|p| p.visible_in(series) && p.available()).map(|p| p.pack).collect())
}

#[derive(Serialize)]
pub struct Reference {
    unavailable: bool,
    current: ContextPack,
    approved: Option<ContextPack>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pin {
    id: String,
    updated_at: String,
    expected: Option<String>,
    remove: bool,
}

#[cfg(test)]
impl Pin {
    pub(crate) fn for_test(id: String, updated_at: String, expected: Option<String>, remove: bool) -> Self {
        Self { id, updated_at, expected, remove }
    }
}

impl StoredPack {
    fn available(&self) -> bool {
        match &self.source {
            Some(linked::Source::Synced(_, file)) => crate::platform::read_note(file, MAX_RAW_BYTES)
                .is_ok_and(|text| !text.trim().is_empty()),
            _ => true,
        }
    }

    fn visible_in(&self, series: Option<Uuid>) -> bool {
        self.source.is_none() || series.is_some_and(|id| self.pins.get(&id) == Some(&self.pack.updated_at))
    }

    fn unlink(&mut self, series: Uuid) -> bool {
        if self.pins.remove(&series).is_none() { return false; }
        self.retained.retain(|v| self.pins.values().any(|version| version == &v.updated_at));
        true
    }
}

// Order the directory entries for the marker, index and pack library on macOS.
pub(crate) fn sync_directory(dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    fs::File::open(dir).and_then(|f| f.sync_all()).map_err(|_| "storage")?;
    Ok(())
}

// The private marker contains only an ID. The series index is the commit point.
// Never drop a retained revision until its series has been durably removed.
pub fn recover_unlink(path: &Path, exists: impl FnOnce(Uuid) -> Result<bool, String>) -> Result<(), String> {
    let pending = path.with_extension("pending-unlink");
    let bytes = match fs::read(&pending) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        other => other.map_err(|_| "storage")?,
    };
    let series = Uuid::from_slice(&bytes).map_err(|_| "corrupt")?;
    if !exists(series)? {
        let mut library = load_packs_from_path(path)?;
        let mut changed = false;
        for p in &mut library { changed |= p.unlink(series); }
        library.retain(|p| p.source.is_none() || !p.pins.is_empty());
        if changed { save_packs_to_path(path, &library)?; }
    }
    sync_directory(path.parent().ok_or("storage")?)?;
    fs::remove_file(pending).map_err(|_| "storage".into())
}

pub fn unlink_series(path: &Path, series: Uuid, commit: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let library = load_packs_from_path(path)?;
    if !library.iter().any(|p| p.pins.contains_key(&series)) { return commit(); }
    let pending = path.with_extension("pending-unlink");
    if pending.try_exists().map_err(|_| "storage")? { return Err("storage".into()); }
    atomic_write_private(&pending, series.as_bytes())?;
    sync_directory(path.parent().ok_or("storage")?)?;
    // Keep the marker if an index write or sync fails. Recovery checks the actual index.
    commit()?;
    recover_unlink(path, |_| Ok(false))
}

pub fn references(path: &Path, series: Uuid, edit: Option<Pin>) -> Result<Vec<Reference>, String> {
    let mut library = load_packs_from_path(path)?;
    if let Some(edit) = edit {
        if let Some(index) = library.iter().position(|p| {
            matches!(p.source, Some(linked::Source::Voice(_))) && p.pack.id == edit.id
        }) {
            // A voice note can leave this project. It cannot be pinned onto another one here.
            if !edit.remove {
                return Err("stale".into());
            }
            let pack = &library[index];
            if pack.pins.get(&series) != edit.expected.as_ref() || pack.pack.updated_at != edit.updated_at {
                return Err("stale".into());
            }
            library.remove(index);
            save_packs_to_path(path, &library)?;
        } else {
            let p = library.iter_mut().find(|p| p.source.is_none() && p.pack.id == edit.id).ok_or("stale")?;
            if p.pins.get(&series) != edit.expected.as_ref() || p.pack.updated_at != edit.updated_at {
                return Err("stale".into());
            }
            if !edit.remove && p.pack.over_budget { return Err("large".into()); }
            p.unlink(series);
            if !edit.remove { p.pins.insert(series, edit.updated_at); }
            save_packs_to_path(path, &library)?;
        }
    }
    library.into_iter().filter(|p| p.visible_in(Some(series))).map(|p| {
        let unavailable = !p.available();
        let approved = match p.pins.get(&series) {
            None => None,
            Some(v) if v == &p.pack.updated_at => Some(p.pack.clone()),
            Some(v) => Some(p.retained.into_iter().find(|r| &r.updated_at == v && r.id == p.pack.id).ok_or("stale")?),
        };
        Ok(Reference { current: p.pack, approved, unavailable })
    }).collect()
}

pub(crate) fn approved_materials(path: &Path, series: Uuid) -> Result<Vec<ContextPack>, String> {
    Ok(references(path, series, None)?.into_iter().filter_map(|r| {
        r.approved.filter(|p| !r.unavailable && !p.over_budget && p.updated_at == r.current.updated_at)
    }).collect())
}

fn build_pack(input: SaveContextPackInput) -> Result<ContextPack, String> {
    let title = input.title.trim();
    if title.is_empty() {
        return Err("Enter a title for this context pack.".into());
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(format!("Title is too long (max {MAX_TITLE_CHARS} characters)."));
    }
    if input.content.len() > MAX_RAW_BYTES {
        return Err("Context content is too large (max 200 KB).".into());
    }
    let raw = input.content.trim();
    if raw.is_empty() {
        return Err("Context content cannot be empty.".into());
    }
    // Persist only the reviewed, locally redacted text — never the unredacted source.
    let (content, redacted_count) = redact_secrets(raw);
    let estimated_tokens = estimate_tokens(&content);
    let over_budget = estimated_tokens > CONTEXT_TOKEN_BUDGET;
    let id = match input.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(existing) => {
            if !existing
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
            {
                return Err("Invalid context pack id.".into());
            }
            existing.to_string()
        }
        None => Uuid::new_v4().to_string(),
    };
    let source_label = input
        .source_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(MAX_SOURCE_CHARS).collect::<String>())
        .unwrap_or_else(|| "Markdown brief".into());

    Ok(ContextPack {
        id,
        title: title.to_string(),
        source_kind: "markdown".into(),
        source_label,
        content,
        redacted_count,
        estimated_tokens,
        over_budget,
        updated_at: Utc::now().to_rfc3339(),
    })
}

pub fn save_pack_to_path(
    path: &Path,
    input: SaveContextPackInput,
) -> Result<SaveContextPackResult, String> {
    let pack = build_pack(input)?;
    let mut packs = load_packs_from_path(path)?;
    if let Some(slot) = packs.iter_mut().find(|p| p.pack.id == pack.id) {
        if slot.source.is_some() { return Err("stale".into()); }
        if slot.pins.values().any(|v| v == &slot.pack.updated_at) {
            slot.retained.push(slot.pack.clone());
        }
        slot.pack = pack.clone();
    } else {
        packs.insert(0, StoredPack { source: None, pack: pack.clone(), pins: Default::default(), retained: Vec::new() });
    }
    save_packs_to_path(path, &packs)?;
    Ok(SaveContextPackResult { packs: packs.into_iter().filter(|p| p.source.is_none()).map(|p| p.pack).collect(), pack })
}

pub fn save_pack(app: &AppHandle, input: SaveContextPackInput) -> Result<SaveContextPackResult, String> {
    let path = context_packs_path(app)?;
    save_pack_to_path(&path, input)
}

pub fn delete_pack_from_path(path: &Path, id: &str) -> Result<Vec<ContextPack>, String> {
    let mut packs = load_packs_from_path(path)?;
    let before = packs.len();
    packs.retain(|p| p.source.is_some() || p.pack.id != id);
    if packs.len() == before {
        return Err("Context pack not found.".into());
    }
    save_packs_to_path(path, &packs)?;
    Ok(packs.into_iter().filter(|p| p.source.is_none()).map(|p| p.pack).collect())
}

pub fn delete_pack(app: &AppHandle, id: &str) -> Result<Vec<ContextPack>, String> {
    let path = context_packs_path(app)?;
    delete_pack_from_path(&path, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_linked_revisions_survive_and_never_cross_series() {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("packs.json");
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let store = |id, text: &str| save_pack_to_path(&path, SaveContextPackInput {
            id, title: "Scope".into(), source_label: None, content: text.into(),
        }).unwrap().pack;
        let v1 = store(None, "Original scope");
        let pin = |series, p: &ContextPack, expected| references(&path, series, Some(Pin {
            id: p.id.clone(), updated_at: p.updated_at.clone(), expected, remove: false,
        }));
        pin(a, &v1, None).unwrap();
        assert!(approved_materials(&path, b).unwrap().is_empty());
        assert_eq!(approved_materials(&path, a).unwrap()[0].content, v1.content);
        pin(b, &v1, None).unwrap();
        let v2 = store(Some(v1.id.clone()), "Revised scope");
        assert!(approved_materials(&path, a).unwrap().is_empty());
        assert!(pin(a, &v1, Some(v1.updated_at.clone())).is_err());
        let old = references(&path, a, None).unwrap();
        assert_eq!(old[0].approved.as_ref().unwrap().content, v1.content);
        assert_eq!(old[0].current.content, v2.content);
        pin(a, &v2, Some(v1.updated_at.clone())).unwrap();
        assert_eq!(references(&path,b,None).unwrap()[0].approved.as_ref().unwrap().content, v1.content);
        let selected = [v1.id.clone()];
        assert!(meeting_packs(&path,Some(b),&selected).is_err());
        assert!(meeting_packs(&path,Some(a),&selected).is_ok());
        assert!(unlink_series(&path,b,|| Err("storage".into())).is_err());
        assert_eq!(references(&path,b,None).unwrap()[0].approved.as_ref().unwrap().content, v1.content);
        let marker = path.with_extension("pending-unlink");
        assert!(marker.exists());
        recover_unlink(&path, |id| Ok(id == b)).unwrap();
        assert_eq!(references(&path,b,None).unwrap()[0].approved.as_ref().unwrap().content, v1.content);
        fs::write(&marker, b.as_bytes()).unwrap();
        recover_unlink(&path, |id| Ok(id != b)).unwrap();
        assert!(!marker.exists());
        assert!(!fs::read_to_string(&path).unwrap().contains(&v1.content));
        assert_eq!(references(&path,a,None).unwrap()[0].approved.as_ref().unwrap().content, v2.content);
        unlink_series(&path,a,|| Ok(())).unwrap();
        assert!(meeting_packs(&path,Some(a),&selected).is_err());
        assert!(meeting_packs(&path,Some(a),&[]).is_ok());
        pin(a, &v2, None).unwrap();
        store(Some(v1.id.clone()), "Newest scope");
        delete_pack_from_path(&path, &v1.id).unwrap();
        assert!(references(&path,a,None).unwrap().is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn redacts_multi_field_quoted_spaced_and_is_idempotent() {
        let sample = format!("sk-{}", "x".repeat(16));
        let raw = format!("{}Key: {sample}", concat!(
            "api_key=sk-proj-exampleSecretKey123456, password=\"my secret pass\"; ",
            "token='abc 12345'\n",
            "{\"client_secret\": \"top secret val\", \"bearer_note\": \"keep\"}\n",
            "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.abcdef\n",
            "Note: keep normal text and token budget 4000\n",
        ));
        let (once, count_once) = redact_secrets(&raw);
        assert_eq!(count_once, 6);
        assert!(!once.contains("exampleSecretKey123456"));
        assert!(!once.contains("my secret pass"));
        assert!(!once.contains("abc 12345"));
        assert!(!once.contains("top secret val"));
        assert!(!once.contains("eyJhbGciOiJIUzI1NiJ9"));
        assert!(!once.contains(&sample));
        assert!(once.contains("keep normal text and token budget 4000"));
        assert!(once.contains("\"my secret pass\"") == false);
        assert!(once.contains("\"[REDACTED_SECRET]\""));
        assert!(once.contains("'[REDACTED_SECRET]'"));
        assert!(!once.contains("[REDACTED_SECRET]]"));
        assert!(!once.contains("[REDACTED_API_KEY]]"));

        let (twice, count_twice) = redact_secrets(&once);
        assert_eq!(twice, once);
        assert_eq!(count_twice, 0);
    }

    #[test]
    fn estimates_budget_without_silent_truncation() {
        let repeated = "示例迁移 UAT validation ".repeat(600);
        let preview = preview_content(&repeated).unwrap();
        assert!(preview.estimated_tokens > CONTEXT_TOKEN_BUDGET);
        assert!(preview.over_budget);
        assert_eq!(preview.redacted_content, repeated.trim());
    }

    #[test]
    fn refuses_to_overwrite_corrupted_store() {
        let dir = std::env::temp_dir().join(format!("openglance-ctx-corrupt-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("context_packs.json");
        fs::write(&path, "{not valid json").unwrap();

        let err = load_packs_from_path(&path).unwrap_err();
        assert!(err.contains("corrupted"));
        assert!(save_pack_to_path(
            &path,
            SaveContextPackInput {
                id: None,
                title: "New".into(),
                source_label: None,
                content: "Safe".into(),
            }
        )
        .is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{not valid json");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn persists_only_redacted_content_with_private_permissions() {
        let dir = std::env::temp_dir().join(format!("openglance-ctx-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("context_packs.json");

        let saved = save_pack_to_path(
            &path,
            SaveContextPackInput {
                id: None,
                title: "Synthetic Brief".into(),
                source_label: Some("brief.md".into()),
                content: "password: \"secret with space\"\nScope: UAT".into(),
            },
        )
        .unwrap();
        assert_eq!(saved.packs.len(), 1);
        assert_eq!(saved.pack.redacted_count, 1);
        assert!(!saved.pack.over_budget);
        assert!(saved.pack.content.contains("[REDACTED_SECRET]"));
        let disk = fs::read_to_string(&path).unwrap();
        assert!(!disk.contains("secret with space"));
        assert!(!disk.contains("rawContent"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        let updated = save_pack_to_path(
            &path,
            SaveContextPackInput {
                id: Some(saved.pack.id.clone()),
                title: "Synthetic Brief v2".into(),
                source_label: Some("brief.md".into()),
                content: "Scope: Singapore UAT".into(),
            },
        )
        .unwrap();
        assert_eq!(updated.packs.len(), 1);
        assert_eq!(updated.pack.title, "Synthetic Brief v2");
        assert_eq!(updated.pack.redacted_count, 0);

        let after_delete = delete_pack_from_path(&path, &saved.pack.id).unwrap();
        assert!(after_delete.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_reuse_the_same_manual_revision_and_destination() {
        let mut settings = Settings { model_mode: ModelMode::Cloud, cloud_disclosure_accepted: true,
            remember_manual_mount: true, cloud_model: "example".into(), ..Settings::default() };
        let mut pack = build_pack(SaveContextPackInput { id: None, title: "Plan".into(),
            source_label: None, content: "First draft".into() }).unwrap();
        let dest = current_llm_destination(&settings);
        assert!(!settings.reuse_manual_mount(&pack, &dest, false));
        settings.manual_approval = Some(crate::state::ManualApproval {
            pack_id: pack.id.clone(), updated_at: pack.updated_at.clone(),
            destination_key: dest.key.clone(),
        });
        let restored: Settings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert!(restored.reuse_manual_mount(&pack, &dest, false));
        assert!(!restored.reuse_manual_mount(&pack, &dest, true));
        settings.remember_manual_mount = false;
        assert!(!settings.reuse_manual_mount(&pack, &dest, false));
        settings.remember_manual_mount = true;
        settings.cloud_model = "another".into();
        assert!(!settings.reuse_manual_mount(&pack, &current_llm_destination(&settings), false));
        pack.updated_at.push('2');
        assert!(!restored.reuse_manual_mount(&pack, &dest, false));
    }

    #[test]
    fn invalidates_cloud_consent_when_endpoint_or_model_changes() {
        let mut settings = Settings::default();
        settings.model_mode = ModelMode::Cloud;
        settings.cloud_provider = CloudProvider::Openai;
        settings.cloud_disclosure_accepted = true;
        settings.cloud_model = "gpt-4.1-mini".into();
        let dest = current_llm_destination(&settings);
        assert!(dest.is_cloud);
        assert!(dest.configured);

        let mounted = MountedContext {
            parts: Vec::new(),
            source_ids: Vec::new(),
            in_flight: Default::default(),
            pack_id: "p1".into(),
            pack_updated_at: "2026-12-28T00:00:00Z".into(),
            title: "Brief".into(),
            source_label: "brief.md".into(),
            content: "Safe facts".into(),
            estimated_tokens: 10,
            redacted_count: 0,
            allow_auto_answer: false,
            cloud_consent_destination: Some(dest.key),
        };
        assert!(build_mounted_meta(Some(&mounted), &settings).unwrap().cloud_consent_granted);

        settings.cloud_model = "gpt-4.1".into();
        assert!(!build_mounted_meta(Some(&mounted), &settings).unwrap().cloud_consent_granted);

        settings.cloud_model = "gpt-4.1-mini".into();
        settings.cloud_provider = CloudProvider::Custom;
        settings.cloud_custom_url = "https://other.example.com/v1".into();
        assert!(!build_mounted_meta(Some(&mounted), &settings).unwrap().cloud_consent_granted);
    }
}
