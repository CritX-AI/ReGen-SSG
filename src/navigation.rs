//! Read-only, event-based YAML navigation for editor language switching.
//!
//! This module deliberately has no filesystem side effects beyond loading the validated
//! project language metadata. Source text is supplied by the caller so editor integrations
//! can index unsaved buffers and the CLI can index stdin without opening a content file.

use anyhow::{Context as _, Result, ensure};
use granit_parser::{Event, Marker, Parser, Span};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::Path;

/// Maximum UTF-8 source-buffer size, shared with normal site text inputs.
pub const SOURCE_TEXT_LIMIT: u64 = crate::files::TEXT_LIMIT;

/// Versioned source-map response returned to editor integrations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceIndex {
    /// Shared source-map wire format version.
    pub format: u8,
    /// Configured locales in their authored order.
    pub languages: Vec<SourceLanguage>,
    /// Every value node in parser event order.
    pub nodes: Vec<SourceNode>,
}

/// Locale metadata used by the source-map language picker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceLanguage {
    /// Configured language directory/code.
    pub code: String,
    /// Authored display name.
    pub name: String,
}

/// One typed path segment in a YAML source node path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum PathSegment {
    /// An exact YAML mapping key.
    Key(String),
    /// An authored sequence index.
    Index(usize),
}

/// YAML value kind represented by a source node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    /// A scalar value, including an authored or implicit null scalar.
    Scalar,
    /// A mapping/object value.
    Mapping,
    /// A sequence/array value.
    Sequence,
    /// An alias value retaining its authored alias location.
    Alias,
}

/// One YAML value node and its half-open source ranges.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceNode {
    /// Exact typed mapping-key/sequence-index path from the document root.
    pub path: Vec<PathSegment>,
    /// YAML value kind.
    pub kind: NodeKind,
    /// Range start, including the containing mapping key when applicable.
    pub start: Position,
    /// Actual value-token start.
    pub value: Position,
    /// Exclusive range end.
    pub end: Position,
}

/// A one-based Unicode-scalar source position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Position {
    /// One-based source line.
    pub line: usize,
    /// One-based Unicode-scalar column; an end position is exclusive.
    pub column: usize,
}

/// Index one current YAML buffer against the site's configured languages.
///
/// `source` is never written or re-read from the site. The only site access is validated
/// read-only loading of `regen.toml` through the same configuration policy used by builds.
/// The parser rejects malformed, empty, multi-document, duplicate-key, and nonscalar-key
/// documents instead of selecting an ambiguous path.
pub fn index_source(site: &Path, source: &str) -> Result<SourceIndex> {
    ensure!(
        source.len() as u64 <= SOURCE_TEXT_LIMIT,
        "source text input exceeds 8 MiB"
    );
    let config = crate::config::Config::load(site)
        .with_context(|| format!("cannot load language configuration from {}", site.display()))?;
    let languages = config
        .languages
        .into_iter()
        .map(|language| SourceLanguage {
            code: language.code,
            name: language.name,
        })
        .collect();
    let nodes = SourceIndexer::new(source).run()?;
    Ok(SourceIndex {
        format: 1,
        languages,
        nodes,
    })
}

struct PendingKey {
    value: String,
    start: Marker,
}

enum Frame {
    Mapping {
        node: usize,
        keys: BTreeSet<String>,
        pending: Option<PendingKey>,
    },
    Sequence {
        node: usize,
        next_index: usize,
    },
}

struct SourceIndexer<'a> {
    source: &'a str,
    nodes: Vec<SourceNode>,
    frames: Vec<Frame>,
    document_started: bool,
}

impl<'a> SourceIndexer<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            nodes: Vec::new(),
            frames: Vec::new(),
            document_started: false,
        }
    }

    fn run(mut self) -> Result<Vec<SourceNode>> {
        for parsed in Parser::new_from_str(self.source) {
            let (event, span) = parsed.context("cannot parse source YAML")?;
            match event {
                Event::DocumentStart(..) => {
                    ensure!(
                        !self.document_started,
                        "multiple YAML documents are not supported by source-map"
                    );
                    self.document_started = true;
                }
                Event::Scalar(value, ..) => self.scalar(value, span)?,
                Event::Alias(_) => {
                    self.begin_node(NodeKind::Alias, span)?;
                }
                Event::MappingStart(..) => {
                    let node = self.begin_node(NodeKind::Mapping, span)?;
                    self.frames.push(Frame::Mapping {
                        node,
                        keys: BTreeSet::new(),
                        pending: None,
                    });
                }
                Event::SequenceStart(..) => {
                    let node = self.begin_node(NodeKind::Sequence, span)?;
                    self.frames.push(Frame::Sequence {
                        node,
                        next_index: 0,
                    });
                }
                Event::MappingEnd | Event::SequenceEnd => {
                    // The parser emits balanced collections or returns an error.
                    let (Frame::Mapping { node, .. } | Frame::Sequence { node, .. }) =
                        self.frames.pop().expect("balanced YAML parser collections");
                    self.nodes[node].end = position(span.end);
                }
                _ => {}
            }
        }
        // A parser-synthesized empty root has no authored token. Quoted empty
        // strings, explicit nulls, and empty flow collections do have a range.
        ensure!(
            self.nodes
                .first()
                .is_some_and(|node| node.start != node.end),
            "empty YAML document is not indexable"
        );
        Ok(self.nodes)
    }

    fn scalar(&mut self, value: std::borrow::Cow<'_, str>, span: Span) -> Result<()> {
        if let Some(Frame::Mapping {
            keys,
            pending: pending @ None,
            ..
        }) = self.frames.last_mut()
        {
            let value = value.into_owned();
            ensure!(
                keys.insert(value.clone()),
                "duplicate YAML mapping key {value:?} is ambiguous"
            );
            *pending = Some(PendingKey {
                value,
                start: span.start,
            });
        } else {
            self.begin_node(NodeKind::Scalar, span)
                .expect("scalar mapping values have a pending key");
        }
        Ok(())
    }

    fn begin_node(&mut self, kind: NodeKind, span: Span) -> Result<usize> {
        let (path, start) = match self.frames.last_mut() {
            None => (Vec::new(), span.start),
            Some(Frame::Sequence { node, next_index }) => {
                let mut path = self.nodes[*node].path.clone();
                path.push(PathSegment::Index(*next_index));
                // An index cannot overflow within the bounded input document.
                *next_index += 1;
                (path, span.start)
            }
            Some(Frame::Mapping { node, pending, .. }) => {
                let key = pending
                    .take()
                    .context("mapping keys must be scalar YAML values")?;
                let mut path = self.nodes[*node].path.clone();
                path.push(PathSegment::Key(key.value));
                (path, key.start)
            }
        };
        let node = self.nodes.len();
        self.nodes.push(SourceNode {
            path,
            kind,
            start: position(start),
            // Implicit nulls have no value token; keep navigation on their key
            // rather than jumping to the next field at the parser's empty span.
            value: position(if kind == NodeKind::Scalar && span.is_empty() {
                start
            } else {
                span.start
            }),
            end: position(span.end),
        });
        Ok(node)
    }
}

fn position(marker: Marker) -> Position {
    Position {
        line: marker.line(),
        column: marker.col() + 1,
    }
}

#[cfg(test)]
#[path = "../tests/unit/navigation.rs"]
mod tests;
