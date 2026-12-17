use std::collections::VecDeque;

use crate::{
    domain::ObjectId,
    git::diff::{Base, ChangedFile, Patch},
    plain::safe_line,
};

pub(crate) struct View {
    pub id: ObjectId,
    pub base: Base,
    pub files: Option<Vec<ChangedFile>>,
    pub selected: usize,
    pub patch: Option<Patch>,
    pub focused_patch: bool,
    pub scroll: usize,
    pub error: Option<String>,
    pub pending: bool,
}

impl View {
    pub fn new(id: ObjectId, base: Base) -> Self {
        Self {
            id,
            base,
            files: None,
            selected: 0,
            patch: None,
            focused_patch: false,
            scroll: 0,
            error: None,
            pending: true,
        }
    }

    pub fn move_file(&mut self, delta: isize, height: usize) -> bool {
        let Some(files) = &self.files else {
            return false;
        };
        let current = self.selected;
        self.selected = current
            .saturating_add_signed(delta)
            .min(files.len().saturating_sub(1));
        if current == self.selected || height == 0 {
            return false;
        }
        self.pending = false;
        self.patch = None;
        self.error = None;
        self.scroll = 0;
        true
    }

    pub fn accept_patch(&mut self, index: usize, patch: Patch) -> bool {
        if index != self.selected {
            return false;
        }
        self.patch = Some(patch);
        self.pending = false;
        self.scroll = 0;
        true
    }

    pub fn base_label(&self) -> String {
        match &self.base {
            Base::Root => "Base: empty tree (root commit)".into(),
            Base::Parent(id) => format!("Base: first parent {id}"),
            Base::Unavailable => "Base unavailable in shallow history".into(),
        }
    }
}

pub(crate) fn file_label(file: &ChangedFile) -> String {
    fn path(bytes: &[u8]) -> String {
        match std::str::from_utf8(bytes) {
            Ok(text) => safe_line(
                &text
                    .replace('\t', "\\t")
                    .replace('\n', "\\n")
                    .replace('\r', "\\r"),
                500,
            ),
            Err(_) => bytes.escape_ascii().take(500).map(char::from).collect(),
        }
    }
    match &file.old {
        Some(old) => format!("{} {} → {}", file.status, path(old), path(&file.path)),
        None => format!("{} {}", file.status, path(&file.path)),
    }
}

#[derive(Clone)]
pub(crate) enum Data {
    Files(Vec<ChangedFile>),
    Patch(Patch),
}

impl Data {
    fn bytes(&self) -> usize {
        match self {
            Self::Files(files) => files
                .iter()
                .map(|file| {
                    file.status.len()
                        + file.path.len()
                        + file.old.as_ref().map_or(0, Vec::len)
                        + std::mem::size_of::<ChangedFile>()
                })
                .sum(),
            Self::Patch(patch) => patch.text.len(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    data: VecDeque<(ObjectId, Option<usize>, Data, usize)>,
    bytes: usize,
}

impl Cache {
    pub fn get(&mut self, id: &ObjectId, index: Option<usize>) -> Option<Data> {
        let offset = self
            .data
            .iter()
            .position(|(key, i, _, _)| key == id && *i == index)?;
        let entry = self.data.remove(offset)?;
        let data = entry.2.clone();
        self.data.push_back(entry);
        Some(data)
    }

    pub fn insert(&mut self, id: ObjectId, index: Option<usize>, data: Data) {
        const BUDGET: usize = 8 * 1024 * 1024;
        let bytes = data.bytes();
        if bytes > BUDGET {
            return;
        }
        if let Some(i) = self
            .data
            .iter()
            .position(|(key, old, _, _)| key == &id && *old == index)
        {
            if let Some((_, _, _, size)) = self.data.remove(i) {
                self.bytes -= size;
            }
        }
        while self.data.len() >= 256 || self.bytes + bytes > BUDGET {
            let (_, _, _, old) = self.data.pop_front().expect("over budget");
            self.bytes -= old;
        }
        self.data.push_back((id, index, data, bytes));
        self.bytes += bytes;
    }
}
