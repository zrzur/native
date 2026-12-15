//! `components/state/stores/Draft.ts`: message drafts per channel, their
//! replies and attachments, the outbox of unsent messages and the message
//! being edited (store key `draft`, this device only).
//!
//! Differences from the web, all in the glue, not the rules:
//! - `sendDraft` is split into pure steps the app drives:
//!   [`Draft::begin_send`] (queue in the outbox, build the request),
//!   [`Draft::upload_for`] / [`Draft::set_uploaded`] per attachment
//!   (`POST {mediaUrl}/attachments[?server=<id>]`, multipart field `file`),
//!   then `POST /channels/{id}/messages` with [`SendPlan::body`] and the
//!   `Idempotency-Key` header, then [`Draft::finish_send_ok`] or
//!   [`Draft::finish_send_error`]. `flushOutbox` is [`Draft::flush_queue`]
//!   plus the same steps per entry, one at a time.
//! - Attachments are files on disk ([`CachedFile::path`]), not `File`
//!   objects; there are no object URLs.
//! - Solid's `set(path, object)` merges objects shallowly: [`Draft::set_draft`]
//!   does the same (a `None` field keeps what was there).
//! - `forDisk` drops end-to-end encrypted chats: the app tells the store which
//!   they are with [`Draft::set_encrypted_chats`] (web: `e2ee/registry`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};

use super::store::{StoreKind, to_value};

/// `ALLOWED_IMAGE_TYPES`: content types shown as image previews.
pub const ALLOWED_IMAGE_TYPES: [&str; 4] = ["image/jpeg", "image/png", "image/gif", "image/webp"];

/// `API.ReplyIntent`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyIntent {
    pub id: String,
    pub mention: bool,
}

/// `DraftData`
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftData {
    /// Message content
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Messages being replied to
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replies: Option<Vec<ReplyIntent>>,
    /// IDs of cached files
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
    /// Send without notifying anyone ("Send silently"; a leading `@silent`
    /// does the same)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silent: Option<bool>,
}

impl DraftData {
    /// Solid's shallow merge of `patch` into this draft.
    fn merge(&mut self, patch: DraftData) {
        if patch.content.is_some() {
            self.content = patch.content;
        }
        if patch.replies.is_some() {
            self.replies = patch.replies;
        }
        if patch.files.is_some() {
            self.files = patch.files;
        }
        if patch.silent.is_some() {
            self.silent = patch.silent;
        }
    }
}

/// `UnsentMessage["status"]`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UnsentStatus {
    Sending,
    Unsent,
    Failed,
}

/// `UnsentMessage`: a message in the outbox.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsentMessage {
    /// Idempotency key
    #[serde(rename = "idempotencyKey")]
    pub idempotency_key: String,
    pub status: UnsentStatus,
    /// API error type of the last failed attempt, shown under the message
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(flatten)]
    pub draft: DraftData,
}

/// `editingMessageId`: a message id, or `true` = "load the newest own
/// message as editor".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditingMessageId {
    Id(String),
    Newest,
}

impl Serialize for EditingMessageId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Id(id) => s.serialize_str(id),
            Self::Newest => s.serialize_bool(true),
        }
    }
}

impl<'de> Deserialize<'de> for EditingMessageId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match Value::deserialize(d)? {
            Value::String(id) => Ok(Self::Id(id)),
            Value::Bool(true) => Ok(Self::Newest),
            _ => Err(serde::de::Error::custom("expected a message id or true")),
        }
    }
}

/// What `setEditingMessage` is given: a message (id and content), `true`, or
/// nothing (stop editing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditingTarget {
    Message { id: String, content: Option<String> },
    Newest,
    None,
}

/// `TextSelection`: the composer selection `insertText` replaces. Indexes
/// are UTF-16 code units, as the web's (and the text input's) are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSelection {
    pub channel_id: String,
    pub start: usize,
    pub end: usize,
}

/// One attachment waiting in a draft (`fileCache` entry). Not stored on disk.
#[derive(Clone, Debug, PartialEq)]
pub struct CachedFile {
    /// The file on disk (the web keeps a `File`)
    pub path: PathBuf,
    /// File name as uploaded (`file.name`)
    pub name: String,
    /// `file.type`
    pub content_type: String,
    /// Image size, when it is an image the app could read
    pub dimensions: Option<(u32, u32)>,
    /// Id given by the file server once uploaded
    pub autumn_id: Option<String>,
    /// Upload progress 0..=1
    pub upload_progress: f64,
    /// Marked as a spoiler
    pub spoiler: bool,
}

impl CachedFile {
    /// A file not uploaded yet.
    pub fn new(
        path: PathBuf,
        name: String,
        content_type: String,
        dimensions: Option<(u32, u32)>,
    ) -> Self {
        Self {
            path,
            name,
            content_type,
            dimensions,
            autumn_id: None,
            upload_progress: 0.0,
            spoiler: false,
        }
    }

    /// Whether it gets an image preview (`dataUri` on the web).
    pub fn is_image(&self) -> bool {
        ALLOWED_IMAGE_TYPES.contains(&self.content_type.as_str())
    }
}

/// `outboxRules.ts` `OutboxOutcome`: what a failed attempt means. The app
/// gets it from `zrzur_core::outbox::outcome_of_error` (a thrown upload
/// error without an API answer is `Wait`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutboxOutcome {
    /// The server has it (an earlier attempt reached it)
    Sent,
    /// The network failed: it waits and is sent again by itself
    Wait,
    /// The server refused it, with its error type
    Failed(Option<String>),
}

/// What [`Draft::begin_send`] decided.
#[derive(Clone, Debug, PartialEq)]
pub enum SendStart {
    /// Nothing to send (empty, or a bare `@silent`)
    Nothing,
    /// Offline: queued as unsent; `flush_queue` sends it later
    Queued { idempotency_key: String },
    /// Send it now
    Send(SendPlan),
}

/// A message on its way: what `sendDraft` builds before posting.
#[derive(Clone, Debug, PartialEq)]
pub struct SendPlan {
    pub channel_id: String,
    pub idempotency_key: String,
    /// Text after a leading `@silent` is taken off (`None` if the draft had none)
    pub content: Option<String>,
    pub replies: Option<Vec<ReplyIntent>>,
    /// `flagsFor(silent)`: `Some(2)` for a silent message
    pub flags: Option<u32>,
    /// Cached file ids to upload, in order
    pub files: Vec<String>,
}

impl SendPlan {
    /// `API.DataMessageSend` with the uploaded attachment ids (left out when
    /// there are none, as the web does for a backend bug).
    pub fn body(&self, attachments: &[String]) -> Value {
        let mut data = serde_json::Map::new();
        if let Some(content) = &self.content {
            data.insert("content".into(), json!(content));
        }
        if let Some(replies) = &self.replies {
            data.insert("replies".into(), to_value(replies));
        }
        if !attachments.is_empty() {
            data.insert("attachments".into(), json!(attachments));
        }
        if let Some(flags) = self.flags {
            data.insert("flags".into(), json!(flags));
        }
        Value::Object(data)
    }
}

/// One attachment upload of a send (`sendDraft`'s XHR).
#[derive(Clone, Debug, PartialEq)]
pub enum UploadStep {
    /// Already uploaded: use this id
    Done(String),
    /// Upload this file under this name (`SPOILER_` prefix for spoilers),
    /// to `{mediaUrl}/attachments{query}`
    Upload {
        path: PathBuf,
        file_name: String,
        query: String,
    },
    /// The file is no longer cached
    Missing,
}

/// `SILENT_FLAG` (`app/interface/scheduled/silent.ts`)
const SILENT_FLAG: u32 = 1 << 1;

/// `takeSilentPrefix` (`app/interface/scheduled/silent.ts`): a leading
/// `@silent` (any case, then whitespace or the end) is taken off.
fn take_silent_prefix(content: Option<&str>) -> (String, bool) {
    let text = content.unwrap_or("");
    let head = text.get(..7);
    if head.is_some_and(|h| h.eq_ignore_ascii_case("@silent")) {
        let rest = &text[7..];
        if rest.is_empty() {
            return (String::new(), true);
        }
        let trimmed = rest.trim_start();
        if trimmed.len() != rest.len() {
            return (trimmed.to_owned(), true);
        }
    }
    (text.to_owned(), false)
}

/// `TypeDraft` plus the store's runtime state (file cache, selection, the
/// encrypted chats), which is never serialised.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Draft {
    /// All active message drafts
    pub drafts: BTreeMap<String, DraftData>,
    /// Unsent messages
    pub outbox: BTreeMap<String, Vec<UnsentMessage>>,
    /// Current message being edited (or the marker to edit the newest one)
    #[serde(
        rename = "editingMessageId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub editing_message_id: Option<EditingMessageId>,
    /// Value of message currently being edited
    #[serde(
        rename = "editingMessageContent",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub editing_message_content: Option<String>,

    #[serde(skip)]
    file_cache: BTreeMap<String, CachedFile>,
    #[serde(skip)]
    text_selection: Option<TextSelection>,
    #[serde(skip)]
    encrypted_chats: BTreeSet<String>,
}

/// Equality of the stored value only (the runtime state is not compared).
impl PartialEq for Draft {
    fn eq(&self, other: &Self) -> bool {
        self.drafts == other.drafts
            && self.outbox == other.outbox
            && self.editing_message_id == other.editing_message_id
            && self.editing_message_content == other.editing_message_content
    }
}

/// `validateReplies`: a non-empty array of `{ id: string, mention: boolean }`.
fn valid_replies(v: Option<&Value>) -> Option<Vec<ReplyIntent>> {
    let list = v?.as_array()?;
    if list.is_empty() {
        return None;
    }
    list.iter()
        .map(|x| {
            Some(ReplyIntent {
                id: x.get("id")?.as_str()?.to_owned(),
                mention: x.get("mention")?.as_bool()?,
            })
        })
        .collect()
}

impl StoreKind for Draft {
    const KEY: &'static str = "draft";

    fn default_value() -> Self {
        Self::default()
    }

    fn clean(input: &Value) -> Self {
        let mut out = Self::default();

        if let Some(map) = input.get("drafts").and_then(Value::as_object) {
            for (channel_id, entry) in map {
                let mut draft = DraftData::default();
                if let Some(content) = entry
                    .get("content")
                    .and_then(Value::as_str)
                    .filter(|c| !c.is_empty())
                {
                    draft.content = Some(content.to_owned());
                }
                draft.replies = valid_replies(entry.get("replies"));
                if draft.content.is_some() || draft.replies.is_some() {
                    out.drafts.insert(channel_id.clone(), draft);
                }
            }
        }

        if let Some(map) = input.get("outbox").and_then(Value::as_object) {
            for (channel_id, entry) in map {
                let mut messages = vec![];
                for message in entry.as_array().into_iter().flatten() {
                    let status = message.get("status").and_then(Value::as_str);
                    let key = message.get("idempotencyKey").and_then(Value::as_str);
                    let content = message.get("content").and_then(Value::as_str);
                    let (Some(status), Some(key), Some(content)) = (status, key, content) else {
                        continue;
                    };
                    if !matches!(status, "sending" | "unsent" | "failed") {
                        continue;
                    }
                    // a message the server refused stays refused across a
                    // restart; everything else waits to be sent again
                    let error = message.get("error").and_then(Value::as_str);
                    let refused = status == "failed" && error.is_some();
                    messages.push(UnsentMessage {
                        idempotency_key: key.to_owned(),
                        status: if refused {
                            UnsentStatus::Failed
                        } else {
                            UnsentStatus::Unsent
                        },
                        error: if refused {
                            error.map(str::to_owned)
                        } else {
                            None
                        },
                        draft: DraftData {
                            content: Some(content.to_owned()),
                            replies: valid_replies(message.get("replies")),
                            files: None,
                            silent: None,
                        },
                    });
                }
                out.outbox.insert(channel_id.clone(), messages);
            }
        }

        out
    }

    /// Drafts and unsent messages of end-to-end encrypted chats (0023) never
    /// reach the device's storage.
    fn for_disk(&self) -> Value {
        let mut value = self.clone();
        for channel in &self.encrypted_chats {
            value.drafts.remove(channel);
            value.outbox.remove(channel);
        }
        to_value(&value)
    }
}

impl Draft {
    /// The end-to-end encrypted chats (web: `encryptedChats`), kept out of
    /// [`StoreKind::for_disk`]. Set again after loading.
    pub fn set_encrypted_chats(&mut self, chats: impl IntoIterator<Item = String>) {
        self.encrypted_chats = chats.into_iter().collect();
    }

    /// The chats set with [`Draft::set_encrypted_chats`].
    pub fn encrypted_chat_ids(&self) -> Vec<String> {
        self.encrypted_chats.iter().cloned().collect()
    }

    /// `getDraft`
    pub fn get_draft(&self, channel_id: &str) -> DraftData {
        self.drafts.get(channel_id).cloned().unwrap_or_default()
    }

    /// `hasDraft`: whether the channel's draft has text.
    pub fn has_draft(&self, channel_id: &str) -> bool {
        self.drafts
            .get(channel_id)
            .is_some_and(|d| d.content.as_deref().is_some_and(|c| !c.is_empty()))
    }

    /// `setDraft`: merges `data` into the channel's draft; `None` clears it.
    pub fn set_draft(&mut self, channel_id: &str, data: Option<DraftData>) {
        match data {
            None => self.clear_draft(channel_id),
            Some(data) => self
                .drafts
                .entry(channel_id.to_owned())
                .or_default()
                .merge(data),
        }
    }

    /// `forgetAccount`: on logout nothing the account was writing stays.
    pub fn forget_account(&mut self) {
        self.file_cache.clear();
        self.drafts.clear();
        self.outbox.clear();
    }

    /// `clearDraft`: empties text, replies and files (`silent` stays).
    pub fn clear_draft(&mut self, channel_id: &str) {
        for file in self.get_draft(channel_id).files.unwrap_or_default() {
            self.file_cache.remove(&file);
        }
        self.set_draft(
            channel_id,
            Some(DraftData {
                content: Some(String::new()),
                replies: Some(vec![]),
                files: Some(vec![]),
                silent: None,
            }),
        );
    }

    /// `popDraft`: takes what is to be sent and leaves the draft empty; files
    /// past `max_attachments` (instance limit `message_attachments`) stay
    /// for the next message. "Send silently" is for one message.
    pub fn pop_draft(&mut self, channel_id: &str, max_attachments: usize) -> DraftData {
        let DraftData {
            content,
            replies,
            files,
            silent,
        } = self.get_draft(channel_id);
        let (sent, kept) = match files {
            Some(mut list) => {
                let rest = list.split_off(max_attachments.min(list.len()));
                (Some(list), Some(rest))
            }
            None => (None, None),
        };
        self.set_draft(
            channel_id,
            Some(DraftData {
                content: Some(String::new()),
                replies: Some(vec![]),
                files: kept,
                silent: Some(false),
            }),
        );
        DraftData {
            content,
            replies,
            files: sent,
            silent,
        }
    }

    /// First part of `sendDraft`. `existing` is an outbox entry being sent
    /// again (retry, flush) or `None` to send the channel's draft. `new_key`
    /// is a fresh ULID, used when the message has no key yet. `offline` is
    /// `!navigator.onLine`.
    pub fn begin_send(
        &mut self,
        channel_id: &str,
        existing: Option<UnsentMessage>,
        new_key: &str,
        offline: bool,
        max_attachments: usize,
    ) -> SendStart {
        let (draft, key) = match existing {
            Some(m) => (m.draft, m.idempotency_key),
            None => (
                self.pop_draft(channel_id, max_attachments),
                new_key.to_owned(),
            ),
        };

        // Check if this is something we can even send (a bare "@silent" is not)
        let typed = take_silent_prefix(draft.content.as_deref());
        if typed.0.trim().is_empty() && draft.files.as_ref().is_none_or(Vec::is_empty) {
            return SendStart::Nothing;
        }

        // A message keeps its key for life: a retry posts under the same one
        let mut list: Vec<UnsentMessage> = self
            .get_pending_messages(channel_id)
            .iter()
            .filter(|e| e.idempotency_key != key)
            .cloned()
            .collect();
        list.push(UnsentMessage {
            idempotency_key: key.clone(),
            status: if offline {
                UnsentStatus::Unsent
            } else {
                UnsentStatus::Sending
            },
            error: None,
            draft: draft.clone(),
        });
        self.outbox.insert(channel_id.to_owned(), list);
        if offline {
            return SendStart::Queued {
                idempotency_key: key,
            };
        }

        let silent = draft.silent.unwrap_or(false) || typed.1;
        SendStart::Send(SendPlan {
            channel_id: channel_id.to_owned(),
            idempotency_key: key,
            content: draft.content.as_ref().map(|_| typed.0),
            replies: draft.replies,
            flags: silent.then_some(SILENT_FLAG),
            files: draft.files.unwrap_or_default(),
        })
    }

    /// The upload of one attachment of a send; `server_id` is the channel's
    /// server (its boost level may allow bigger files).
    pub fn upload_for(&self, file_id: &str, server_id: Option<&str>) -> UploadStep {
        let Some(file) = self.file_cache.get(file_id) else {
            return UploadStep::Missing;
        };
        if let Some(id) = &file.autumn_id {
            return UploadStep::Done(id.clone());
        }
        let file_name = if file.spoiler {
            format!("SPOILER_{}", file.name)
        } else {
            file.name.clone()
        };
        let query = server_id
            .map(|s| format!("?server={}", encode_uri_component(s)))
            .unwrap_or_default();
        UploadStep::Upload {
            path: file.path.clone(),
            file_name,
            query,
        }
    }

    /// Upload progress of a file (0..=1; 1 when it ended either way).
    pub fn set_upload_progress(&mut self, file_id: &str, progress: f64) {
        if let Some(f) = self.file_cache.get_mut(file_id) {
            f.upload_progress = progress;
        }
    }

    /// The file server's id for an uploaded file (kept for a retry).
    pub fn set_uploaded(&mut self, file_id: &str, autumn_id: &str) {
        if let Some(f) = self.file_cache.get_mut(file_id) {
            f.autumn_id = Some(autumn_id.to_owned());
        }
    }

    /// The message was posted: its files and its outbox entry go.
    pub fn finish_send_ok(&mut self, plan: &SendPlan) {
        for file in &plan.files {
            self.remove_file(&plan.channel_id, file);
        }
        self.remove_from_outbox(&plan.channel_id, &plan.idempotency_key);
    }

    /// The post (or an upload) failed. Returns whether the queue should be
    /// tried again later (`#scheduleFlush`, delay `outboxRetryDelay`).
    pub fn finish_send_error(
        &mut self,
        channel_id: &str,
        idempotency_key: &str,
        outcome: OutboxOutcome,
    ) -> bool {
        if outcome == OutboxOutcome::Sent {
            // an earlier attempt reached the server: this message is posted
            self.remove_from_outbox(channel_id, idempotency_key);
            return false;
        }
        let wait = outcome == OutboxOutcome::Wait;
        if let Some(list) = self.outbox.get_mut(channel_id) {
            for entry in list
                .iter_mut()
                .filter(|e| e.idempotency_key == idempotency_key)
            {
                match &outcome {
                    OutboxOutcome::Failed(error) => {
                        entry.status = UnsentStatus::Failed;
                        entry.error = error.clone();
                    }
                    _ => {
                        entry.status = UnsentStatus::Unsent;
                        entry.error = None;
                    }
                }
            }
        }
        wait
    }

    fn remove_from_outbox(&mut self, channel_id: &str, key: &str) {
        let list: Vec<UnsentMessage> = self
            .get_pending_messages(channel_id)
            .iter()
            .filter(|e| e.idempotency_key != key)
            .cloned()
            .collect();
        self.outbox.insert(channel_id.to_owned(), list);
    }

    /// `flushOutbox`'s order: per channel (as stored), the entries that wait
    /// to be sent (`waitsToBeSent`: status unsent), oldest first. Send them
    /// one at a time with [`Self::begin_send`]; when one still waits after
    /// its attempt, stop that pass (the web breaks out of the channel).
    pub fn flush_queue(&self) -> Vec<(String, UnsentMessage)> {
        self.outbox
            .iter()
            .flat_map(|(channel, list)| {
                list.iter()
                    .filter(|e| e.status == UnsentStatus::Unsent)
                    .map(move |e| (channel.clone(), e.clone()))
            })
            .collect()
    }

    /// Whether an outbox entry still waits to be sent (after an attempt).
    pub fn still_waits(&self, channel_id: &str, key: &str) -> bool {
        self.get_pending_messages(channel_id)
            .iter()
            .any(|e| e.idempotency_key == key && e.status == UnsentStatus::Unsent)
    }

    /// `retrySend`: the entry to pass to [`Self::begin_send`] again (same key).
    pub fn retry_send(&self, channel_id: &str, idempotency_key: &str) -> Option<UnsentMessage> {
        self.outbox
            .get(channel_id)?
            .iter()
            .find(|e| e.idempotency_key == idempotency_key)
            .cloned()
    }

    /// `cancelSend`
    pub fn cancel_send(&mut self, channel_id: &str, idempotency_key: &str) {
        self.remove_from_outbox(channel_id, idempotency_key);
    }

    /// `getPendingMessages`
    pub fn get_pending_messages(&self, channel_id: &str) -> &[UnsentMessage] {
        self.outbox
            .get(channel_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// `setSelection` (UTF-16 offsets)
    pub fn set_selection(&mut self, channel_id: &str, start: usize, end: usize) {
        self.text_selection = Some(TextSelection {
            channel_id: channel_id.to_owned(),
            start,
            end,
        });
    }

    /// `insertText` without an open message box (the open box inserts at its
    /// own cursor, like the emoji picker: the app does that itself). Returns
    /// whether there was a selection to insert into.
    pub fn insert_text(&mut self, text: &str) -> bool {
        let Some(sel) = self.text_selection.clone() else {
            return false;
        };
        let content: Vec<u16> = self
            .get_draft(&sel.channel_id)
            .content
            .unwrap_or_default()
            .encode_utf16()
            .collect();
        let start = sel.start.min(content.len());
        let end = sel.end.min(content.len()).max(start);
        let inserted: Vec<u16> = text.encode_utf16().collect();
        let mut next = content[..start].to_vec();
        next.extend_from_slice(&inserted);
        next.extend_from_slice(&content[end..]);
        self.set_draft(
            &sel.channel_id,
            Some(DraftData {
                content: Some(String::from_utf16_lossy(&next)),
                ..Default::default()
            }),
        );
        let at = start + inserted.len();
        self.text_selection = Some(TextSelection {
            start: at,
            end: at,
            ..sel
        });
        true
    }

    /// `addReply`. `mention_reply` is the layout section `MENTION_REPLY`
    /// (the last mention choice), `max_replies` the instance's
    /// `message_replies` limit. Returns whether a reply was added; the app
    /// also focuses the composer, as the web does.
    pub fn add_reply(
        &mut self,
        channel_id: &str,
        message_id: &str,
        author_id: &str,
        self_id: &str,
        mention_reply: bool,
        max_replies: usize,
    ) -> bool {
        let replies = self.get_draft(channel_id).replies.unwrap_or_default();
        // Ignore if reply already exists
        if replies.iter().any(|r| r.id == message_id) || replies.len() >= max_replies {
            return false;
        }
        // We should not mention ourselves, otherwise use previous mention state
        let mention = author_id != self_id && mention_reply;
        let mut next = replies;
        next.push(ReplyIntent {
            id: message_id.to_owned(),
            mention,
        });
        self.set_draft(
            channel_id,
            Some(DraftData {
                replies: Some(next),
                ..Default::default()
            }),
        );
        true
    }

    /// `toggleReplyMention`. Returns the new mention state, which the app
    /// saves as the layout section `MENTION_REPLY` (the web's side effect).
    pub fn toggle_reply_mention(&mut self, channel_id: &str, message_id: &str) -> Option<bool> {
        let mut replies = self.get_draft(channel_id).replies?;
        let mut changed = None;
        for reply in replies.iter_mut().filter(|r| r.id == message_id) {
            reply.mention = !reply.mention;
            changed = Some(reply.mention);
        }
        self.set_draft(
            channel_id,
            Some(DraftData {
                replies: Some(replies),
                ..Default::default()
            }),
        );
        changed
    }

    /// `removeReply`
    pub fn remove_reply(&mut self, channel_id: &str, message_id: &str) {
        if let Some(mut replies) = self.get_draft(channel_id).replies {
            replies.retain(|r| r.id != message_id);
            self.set_draft(
                channel_id,
                Some(DraftData {
                    replies: Some(replies),
                    ..Default::default()
                }),
            );
        }
    }

    /// `addFile`: `file_id` is a fresh unique id (`insecureUniqueId`); the
    /// app reads the image size before, as the web does.
    pub fn add_file(&mut self, channel_id: &str, file_id: &str, file: CachedFile) {
        self.file_cache.insert(file_id.to_owned(), file);
        let mut files = self.get_draft(channel_id).files.unwrap_or_default();
        files.push(file_id.to_owned());
        self.set_draft(
            channel_id,
            Some(DraftData {
                files: Some(files),
                ..Default::default()
            }),
        );
    }

    /// `removeFile`
    pub fn remove_file(&mut self, channel_id: &str, file_id: &str) {
        self.file_cache.remove(file_id);
        if let Some(mut files) = self.get_draft(channel_id).files {
            files.retain(|f| f != file_id);
            self.set_draft(
                channel_id,
                Some(DraftData {
                    files: Some(files),
                    ..Default::default()
                }),
            );
        }
    }

    /// `getFile`
    pub fn get_file(&self, file_id: &str) -> Option<&CachedFile> {
        self.file_cache.get(file_id)
    }

    /// `isFileSpoiler`
    pub fn is_file_spoiler(&self, file_id: &str) -> bool {
        self.file_cache.get(file_id).is_some_and(|f| f.spoiler)
    }

    /// `toggleFileSpoiler`
    pub fn toggle_file_spoiler(&mut self, file_id: &str) {
        if let Some(f) = self.file_cache.get_mut(file_id) {
            f.spoiler = !f.spoiler;
        }
    }

    /// `hasAdditionalElements`: replies or files present.
    pub fn has_additional_elements(&self, channel_id: &str) -> bool {
        let d = self.get_draft(channel_id);
        d.replies.is_some_and(|r| !r.is_empty()) || d.files.is_some_and(|f| !f.is_empty())
    }

    /// `popFromDraft`: removes the last reply, else the last file (Backspace
    /// in an empty composer). Returns whether something was removed. As on
    /// the web, a removed file stays in the cache.
    pub fn pop_from_draft(&mut self, channel_id: &str) -> bool {
        let d = self.get_draft(channel_id);
        if let Some(mut replies) = d.replies.filter(|r| !r.is_empty()) {
            replies.pop();
            self.set_draft(
                channel_id,
                Some(DraftData {
                    replies: Some(replies),
                    ..Default::default()
                }),
            );
            return true;
        }
        if let Some(mut files) = d.files.filter(|f| !f.is_empty()) {
            files.pop();
            self.set_draft(
                channel_id,
                Some(DraftData {
                    files: Some(files),
                    ..Default::default()
                }),
            );
            return true;
        }
        false
    }

    /// `setEditingMessage`
    pub fn set_editing_message(&mut self, target: EditingTarget) {
        match target {
            EditingTarget::Message { id, content } => {
                self.editing_message_content = content;
                self.editing_message_id = Some(EditingMessageId::Id(id));
            }
            EditingTarget::Newest => {
                self.editing_message_content = None;
                self.editing_message_id = Some(EditingMessageId::Newest);
            }
            EditingTarget::None => {
                self.editing_message_content = None;
                self.editing_message_id = None;
            }
        }
    }

    /// `setEditingMessageContent`
    pub fn set_editing_message_content(&mut self, content: &str) {
        self.editing_message_content = Some(content.to_owned());
    }
}

/// `encodeURIComponent` for an id.
fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(content: &str) -> Option<DraftData> {
        Some(DraftData {
            content: Some(content.into()),
            ..Default::default()
        })
    }

    fn send(store: &mut Draft, key: &str) -> SendStart {
        store.begin_send("C1", None, key, false, 5)
    }

    // ---- Draft.silent.dom.test.tsx ("silent messages") ----

    #[test]
    fn silent_prefix_is_taken_off_and_flag_set() {
        let mut store = Draft::default_value();
        store.set_draft("C1", text("@silent good night"));
        let SendStart::Send(plan) = send(&mut store, "k1") else {
            panic!("not sent")
        };
        let body = plan.body(&[]);
        assert_eq!(body["content"], "good night");
        assert_eq!(body["flags"], 2);
    }

    #[test]
    fn composer_choice_works_for_one_message() {
        let mut store = Draft::default_value();
        store.set_draft(
            "C1",
            Some(DraftData {
                content: Some("quiet".into()),
                silent: Some(true),
                ..Default::default()
            }),
        );
        let SendStart::Send(plan) = send(&mut store, "k1") else {
            panic!()
        };
        assert_eq!(plan.body(&[])["flags"], 2);
        assert_eq!(store.get_draft("C1").silent, Some(false));

        store.set_draft("C1", text("loud"));
        let SendStart::Send(plan) = send(&mut store, "k2") else {
            panic!()
        };
        let body = plan.body(&[]);
        assert!(body.get("flags").is_none());
        assert_eq!(body["content"], "loud");
    }

    #[test]
    fn bare_silent_sends_nothing() {
        let mut store = Draft::default_value();
        store.set_draft("C1", text("@silent "));
        assert_eq!(send(&mut store, "k1"), SendStart::Nothing);
    }

    // ---- extra ----

    #[test]
    fn clean_keeps_valid_drafts_and_outbox() {
        let input = serde_json::json!({
            "drafts": {
                "A": {"content": "hi", "files": ["x"], "silent": true},
                "B": {"content": ""},
                "C": {"replies": [{"id": "m", "mention": true}]},
                "D": {"replies": [{"id": "m", "mention": "yes"}]},
            },
            "outbox": {
                "A": [
                    {"idempotencyKey": "1", "status": "sending", "content": "a", "files": ["f"]},
                    {"idempotencyKey": "2", "status": "failed", "content": "b", "error": "MissingPermission"},
                    {"idempotencyKey": "3", "status": "failed", "content": "c"},
                    {"idempotencyKey": "4", "status": "weird", "content": "d"},
                ],
                "B": "junk",
            },
            "editingMessageId": "M",
        });
        let c = Draft::clean(&input);
        assert_eq!(c.drafts.len(), 2);
        assert_eq!(
            c.drafts["A"],
            DraftData {
                content: Some("hi".into()),
                ..Default::default()
            }
        );
        let a = &c.outbox["A"];
        assert_eq!(a.len(), 3);
        assert_eq!(
            (a[0].status, a[1].status, a[2].status),
            (
                UnsentStatus::Unsent,
                UnsentStatus::Failed,
                UnsentStatus::Unsent
            )
        );
        assert_eq!(a[1].error.as_deref(), Some("MissingPermission"));
        assert!(c.outbox["B"].is_empty());
        assert_eq!(c.editing_message_id, None);
        // the JSON shape is the web's
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(
            v["outbox"]["A"][1],
            serde_json::json!({"idempotencyKey": "2", "status": "failed", "error": "MissingPermission", "content": "b"})
        );
    }

    #[test]
    fn encrypted_chats_stay_off_disk() {
        let mut store = Draft::default_value();
        store.set_draft("E", text("secret"));
        store.set_draft("P", text("plain"));
        store.set_encrypted_chats(["E".to_owned()]);
        let v = store.for_disk();
        assert!(v["drafts"].get("E").is_none());
        assert_eq!(v["drafts"]["P"]["content"], "plain");
    }

    #[test]
    fn replies_merge_and_toggle() {
        let mut store = Draft::default_value();
        store.set_draft("C1", text("hey"));
        assert!(store.add_reply("C1", "m1", "other", "me", true, 5));
        assert!(!store.add_reply("C1", "m1", "other", "me", true, 5));
        assert!(store.add_reply("C1", "m2", "me", "me", true, 5));
        let d = store.get_draft("C1");
        assert_eq!(d.content.as_deref(), Some("hey"));
        assert_eq!(
            d.replies
                .as_ref()
                .unwrap()
                .iter()
                .map(|r| r.mention)
                .collect::<Vec<_>>(),
            vec![true, false]
        );
        assert_eq!(store.toggle_reply_mention("C1", "m1"), Some(false));
        assert!(!store.add_reply("C1", "m3", "x", "me", true, 2));
        assert!(store.pop_from_draft("C1"));
        assert_eq!(store.get_draft("C1").replies.unwrap().len(), 1);
        store.remove_reply("C1", "m1");
        assert!(!store.has_additional_elements("C1"));
        assert!(store.has_draft("C1"));
    }

    #[test]
    fn files_upload_and_overflow() {
        let mut store = Draft::default_value();
        for i in 0..3 {
            let f = CachedFile::new(
                format!("/tmp/{i}.png").into(),
                format!("{i}.png"),
                "image/png".into(),
                None,
            );
            store.add_file("C1", &format!("f{i}"), f);
        }
        store.toggle_file_spoiler("f0");
        assert!(store.get_file("f0").unwrap().is_image());
        let SendStart::Send(plan) = store.begin_send("C1", None, "k", false, 2) else {
            panic!()
        };
        assert_eq!(plan.files, vec!["f0", "f1"]);
        assert_eq!(store.get_draft("C1").files.unwrap(), vec!["f2"]);
        match store.upload_for("f0", Some("S 1")) {
            UploadStep::Upload {
                file_name, query, ..
            } => {
                assert_eq!(file_name, "SPOILER_0.png");
                assert_eq!(query, "?server=S%201");
            }
            other => panic!("{other:?}"),
        }
        store.set_uploaded("f0", "A0");
        assert_eq!(store.upload_for("f0", None), UploadStep::Done("A0".into()));
        assert_eq!(
            plan.body(&["A0".into()])["attachments"],
            serde_json::json!(["A0"])
        );
        store.finish_send_ok(&plan);
        assert!(store.get_file("f0").is_none());
        assert!(store.get_pending_messages("C1").is_empty());
    }

    #[test]
    fn outbox_outcomes_and_offline() {
        let mut store = Draft::default_value();
        store.set_draft("C1", text("one"));
        assert_eq!(
            store.begin_send("C1", None, "k1", true, 5),
            SendStart::Queued {
                idempotency_key: "k1".into()
            }
        );
        assert_eq!(store.flush_queue().len(), 1);
        let entry = store.retry_send("C1", "k1").unwrap();
        let SendStart::Send(plan) = store.begin_send("C1", Some(entry), "unused", false, 5) else {
            panic!()
        };
        assert_eq!(plan.idempotency_key, "k1");
        assert_eq!(store.get_pending_messages("C1").len(), 1);
        assert!(store.finish_send_error("C1", "k1", OutboxOutcome::Wait));
        assert!(store.still_waits("C1", "k1"));
        assert!(!store.finish_send_error(
            "C1",
            "k1",
            OutboxOutcome::Failed(Some("TooLong".into()))
        ));
        assert_eq!(
            store.get_pending_messages("C1")[0].error.as_deref(),
            Some("TooLong")
        );
        assert!(store.flush_queue().is_empty());
        store.finish_send_error("C1", "k1", OutboxOutcome::Sent);
        assert!(store.get_pending_messages("C1").is_empty());
    }

    #[test]
    fn insert_text_uses_utf16_selection() {
        let mut store = Draft::default_value();
        store.set_draft("C1", text("a😀b"));
        assert!(!store.insert_text("x"));
        store.set_selection("C1", 3, 3);
        assert!(store.insert_text("X"));
        assert!(store.insert_text("Y"));
        assert_eq!(store.get_draft("C1").content.as_deref(), Some("a😀XYb"));
    }

    #[test]
    fn editing_state_and_forget() {
        let mut store = Draft::default_value();
        store.set_editing_message(EditingTarget::Newest);
        assert_eq!(
            serde_json::to_value(&store).unwrap()["editingMessageId"],
            true
        );
        store.set_editing_message(EditingTarget::Message {
            id: "M".into(),
            content: Some("old".into()),
        });
        store.set_editing_message_content("new");
        assert_eq!(store.editing_message_content.as_deref(), Some("new"));
        store.set_draft("C1", text("x"));
        store.forget_account();
        assert!(store.drafts.is_empty());
        store.set_editing_message(EditingTarget::None);
        assert_eq!(store, Draft::default_value());
    }
}
