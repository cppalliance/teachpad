//! The journal retains exact submissions. The single Markdown file is a
//! replaceable view, generated locally on each send and organized on Save.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::{Document, Receipt};
use crate::LessonPack;

#[derive(Clone)]
pub(super) struct Notebook {
    folder: PathBuf,
    title: String,
}

#[derive(Serialize, Deserialize, PartialEq)]
pub(super) struct Note {
    pub(super) id: String,
    pub(super) page: String,
    pub(super) number: u32,
    pub(super) title: String,
    pub(super) text: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Journal {
    notes: Vec<Note>,
    formatted: Option<String>,
}

#[derive(Serialize)]
struct Page<'a> {
    heading: String,
    notes: Vec<&'a str>,
}

pub(super) struct Snapshot {
    count: usize,
    headings: Vec<String>,
    input: String,
}

impl Snapshot {
    pub(super) fn input(&self) -> &str {
        &self.input
    }

    fn accepts(&self, draft: &str) -> bool {
        // A missing, reordered or unexpected page is a failed draft. Keep the
        // original notes available even when the provider truncates output.
        let headings = draft
            .lines()
            .filter(|line| line.starts_with("# ") || line.starts_with("## "));
        headings.eq(self.headings.iter().map(String::as_str))
            && draft
                .split("\n## ")
                .all(|part| part.lines().skip(1).any(|s| !s.trim().is_empty()))
            && draft.starts_with("## ")
    }
}

impl Journal {
    fn pages(&self) -> Vec<Page<'_>> {
        let mut pages = BTreeMap::new();
        for note in &self.notes {
            let page = pages
                .entry((note.number, &note.page))
                .or_insert_with(|| Page {
                    heading: format!("## Page {} · {}", note.number, one_line(&note.title)),
                    notes: Vec::new(),
                });
            page.notes.push(note.text.as_str());
        }
        pages.into_values().collect()
    }

    fn markdown(&self, title: &str) -> String {
        let mut text = format!("# {} — Review\n\n", one_line(title));
        if let Some(formatted) = &self.formatted {
            text.push_str(formatted);
            text.push('\n');
            return text;
        }
        for page in self.pages() {
            text.push_str(&page.heading);
            text.push_str("\n\n");
            for note in page.notes {
                text.push_str("- ");
                text.push_str(&note.trim().replace("\r\n", "\n").replace('\n', "\n  "));
                text.push_str("\n\n");
            }
        }
        text
    }
}

fn one_line(text: &str) -> String {
    text.trim().replace(['\n', '\r'], " ")
}

impl Notebook {
    pub(super) fn new(root: &Path, lesson: &LessonPack) -> Self {
        // Paths are derived from the selected pack, never from the page,
        // reviewer message or a path supplied by the website.
        let title = lesson.title();
        let key = lesson.id().filter(|id| !id.is_empty()).unwrap_or(title);
        let digest = format!("{:x}", Sha256::digest(key));
        let slug: String = title
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == ' ')
            .take(44)
            .collect();
        let folder = root.join(format!("{}-{}", slug.trim(), &digest[..16]));
        Self {
            folder,
            title: title.to_owned(),
        }
    }

    fn receipt(&self, journal: &Journal) -> Receipt {
        Receipt {
            count: journal.notes.len(),
            path: self.folder.join("review.md").display().to_string(),
        }
    }

    fn write(&self, journal: &Journal) -> Result<Document, StatusCode> {
        let markdown = journal.markdown(&self.title);
        let bytes = serde_json::to_vec(journal).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        replace(&self.folder, "notes.json", &bytes).map_err(storage_error)?;
        replace(&self.folder, "review.md", markdown.as_bytes()).map_err(storage_error)?;
        Ok(Document {
            receipt: self.receipt(journal),
            formatted: journal.formatted.is_some(),
            markdown,
        })
    }

    async fn access<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&Self, Journal) -> Result<T, StatusCode> + Send + 'static,
    ) -> Result<T, StatusCode> {
        let book = self.clone();
        tokio::task::spawn_blocking(move || {
            fs::create_dir_all(&book.folder).map_err(storage_error)?;
            // Different tabs and different TeachPad processes can review one
            // pack. Lock a stable file across the read and atomic replacement.
            let lock = File::options()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(book.folder.join(".lock"))
                .map_err(storage_error)?;
            lock.lock().map_err(storage_error)?;
            let journal = match fs::read(book.folder.join("notes.json")) {
                Ok(data) => {
                    serde_json::from_slice(&data).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => Journal::default(),
                Err(error) => return Err(storage_error(error)),
            };
            operation(&book, journal)
        })
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    }

    pub(super) async fn status(&self) -> Result<Receipt, StatusCode> {
        self.access(|book, journal| Ok(book.receipt(&journal)))
            .await
    }

    pub(super) async fn record(&self, note: Note) -> Result<Receipt, StatusCode> {
        self.access(move |book, mut journal| {
            if let Some(prior) = journal.notes.iter().find(|entry| entry.id == note.id) {
                if prior != &note {
                    return Err(StatusCode::CONFLICT);
                }
            } else {
                journal.notes.push(note);
                journal.formatted = None;
            }
            // Replay also repairs the Markdown if the first write committed
            // the journal but failed before replacing the document.
            Ok(book.write(&journal)?.receipt)
        })
        .await
    }

    pub(super) async fn snapshot(&self) -> Result<Snapshot, StatusCode> {
        self.access(|_, journal| {
            if journal.notes.is_empty() {
                return Err(StatusCode::CONFLICT);
            }
            let pages = journal.pages();
            let input =
                serde_json::to_string(&pages).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let headings = pages.into_iter().map(|page| page.heading).collect();
            Ok(Snapshot {
                count: journal.notes.len(),
                headings,
                input,
            })
        })
        .await
    }

    pub(super) async fn finish(
        &self,
        snapshot: Snapshot,
        draft: Option<String>,
    ) -> Result<Document, StatusCode> {
        self.access(move |book, mut journal| {
            if journal.notes.len() != snapshot.count {
                return Err(StatusCode::CONFLICT);
            }
            if let Some(body) = draft.filter(|draft| snapshot.accepts(draft.trim())) {
                journal.formatted = Some(body.trim().to_owned());
            }
            book.write(&journal)
        })
        .await
    }
}

fn replace(folder: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(folder.join(name))?;
    Ok(())
}

fn storage_error(error: impl std::fmt::Display) -> StatusCode {
    tracing::warn!(%error, "could not read or write review notes");
    StatusCode::INTERNAL_SERVER_ERROR
}
