//! The collections of scenes: each one a file of its own, and the list of them.
//!
//! The first one is `escenas.json`, where the scenes were before there were
//! collections (and where an earlier version looks for them). The others go in
//! the folder `colecciones`. The list, with their names, is `colecciones.json`.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::i18n::tr;
use crate::scenes::free_name;
use crate::{log, paths};

/// The file of the scenes of always, inside the data folder.
pub const FIRST: &str = "escenas.json";
const FOLDER: &str = "colecciones";
const LIST: &str = "colecciones.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Its file, inside the data folder, with forward slashes. It never changes:
    /// it is what the settings remember.
    pub file: String,
    pub name: String,
}

/// The collections there are, in the order they were made. Never empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shelf {
    folder: PathBuf,
    entries: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Listed {
    collections: Vec<Entry>,
}

/// Whether `file` is one this program would write: never outside the data folder.
fn allowed(file: &str) -> bool {
    let inside = file.strip_prefix(FOLDER).and_then(|rest| rest.strip_prefix('/'));
    file == FIRST || inside.is_some_and(|name| name.ends_with(".json") && !name.contains(['/', '\\', ':']))
}

impl Shelf {
    pub fn load() -> Shelf {
        Shelf::load_from(paths::data_dir())
    }

    fn load_from(folder: PathBuf) -> Shelf {
        let listed = std::fs::read_to_string(folder.join(LIST)).ok().and_then(|text| {
            serde_json::from_str::<Listed>(&text)
                .inspect_err(|error| log::warning(&format!("Lista de colecciones ilegible: {error}")))
                .ok()
        });
        let mut entries = listed.map(|listed| listed.collections).unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        entries.retain(|entry| allowed(&entry.file) && seen.insert(entry.file.clone()));
        let mut shelf = Shelf { folder, entries };
        shelf.find_lost();
        shelf
    }

    /// Adds the files that are there and not in the list (it was lost or damaged).
    fn find_lost(&mut self) {
        let mut files: Vec<String> = std::fs::read_dir(self.folder.join(FOLDER))
            .into_iter()
            .flatten()
            .filter_map(|file| file.ok()?.file_name().into_string().ok())
            .map(|name| format!("{FOLDER}/{name}"))
            .filter(|file| allowed(file))
            .collect();
        files.sort();
        if self.folder.join(FIRST).exists() || (files.is_empty() && self.entries.is_empty()) {
            files.insert(0, FIRST.to_string());
        }
        for file in files {
            if !self.entries.iter().any(|entry| entry.file == file) {
                let name = self.free_name(tr("Mis escenas", "My scenes"));
                // The one of always is the first.
                let at = if file == FIRST { 0 } else { self.entries.len() };
                self.entries.insert(at, Entry { file, name });
            }
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn get(&self, file: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.file == file)
    }

    /// `file`, or the first one if there is no such collection.
    pub fn or_first(&self, file: &str) -> String {
        self.get(file).unwrap_or(&self.entries[0]).file.clone()
    }

    /// Where the scenes of a collection are.
    pub fn path(&self, file: &str) -> PathBuf {
        self.folder.join(file)
    }

    fn free_name(&self, base: &str) -> String {
        free_name(base, self.entries.iter().map(|entry| entry.name.as_str()))
    }

    /// A new one called `name` (with a number if there is one called so), whose
    /// scenes are for the caller to save. Returns its file.
    pub fn add(&mut self, name: &str) -> String {
        let name = self.free_name(name.trim());
        let file = (1..)
            .map(|number| format!("{FOLDER}/{number}.json"))
            .find(|file| self.get(file).is_none() && !self.path(file).exists())
            .unwrap_or_default();
        self.entries.push(Entry { file: file.clone(), name });
        self.save();
        file
    }

    pub fn rename(&mut self, file: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() || self.get(file).is_none_or(|entry| entry.name == name) {
            return;
        }
        let others = self.entries.iter().filter(|entry| entry.file != file).map(|entry| entry.name.as_str());
        let name = free_name(name, others);
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.file == file) {
            entry.name = name;
        }
        self.save();
    }

    /// Takes a collection out. Its file is not deleted: it is put aside, in case it
    /// was a mistake. The last one stays.
    pub fn remove(&mut self, file: &str) -> io::Result<()> {
        if self.entries.len() < 2 || self.get(file).is_none() {
            return Err(io::Error::other("the only collection"));
        }
        let path = self.path(file);
        if path.exists() {
            let aside = (1..)
                .map(|number| self.folder.join(FOLDER).join(format!("eliminada-{number}.txt")))
                .find(|aside| !aside.exists())
                .unwrap_or_default();
            std::fs::create_dir_all(self.folder.join(FOLDER))?;
            std::fs::rename(path, aside)?;
        }
        self.entries.retain(|entry| entry.file != file);
        self.save();
        Ok(())
    }

    fn save(&self) {
        let listed = Listed { collections: self.entries.clone() };
        let text = serde_json::to_string_pretty(&listed).unwrap_or_default();
        if let Err(error) = write_whole(&self.folder.join(LIST), &text) {
            log::warning(&format!("No se pudo guardar la lista de colecciones: {error}"));
        }
    }
}

/// Writes a file aside and then puts it in place, so a cut never leaves half of it.
pub(crate) fn write_whole(file: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temporary = file.with_extension("json.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("sharkstream-colecciones-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn names(shelf: &Shelf) -> Vec<&str> {
        shelf.entries().iter().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn the_scenes_of_always_are_the_first_collection() {
        let base = folder("primera");
        std::fs::write(base.join(FIRST), "{}").unwrap();
        let mut shelf = Shelf::load_from(base.clone());
        assert_eq!(shelf.entries().len(), 1);
        assert_eq!(shelf.or_first("colecciones/7.json"), FIRST);
        assert_eq!(shelf.path(FIRST), base.join(FIRST));

        let video = shelf.add("Grabación");
        let again = shelf.add(" Grabación ");
        assert_eq!((video.as_str(), again.as_str()), ("colecciones/1.json", "colecciones/2.json"));
        assert_eq!(names(&shelf)[1..], ["Grabación", "Grabación 2"]);
        shelf.rename(&again, "Colab");
        shelf.rename(&again, "  ");
        // The same name is not one more.
        shelf.rename(&video, "Grabación");
        assert_eq!(names(&shelf)[1..], ["Grabación", "Colab"]);
        // The same after closing.
        assert_eq!(Shelf::load_from(base.clone()), shelf);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_collection_taken_out_is_put_aside() {
        let base = folder("fuera");
        let mut shelf = Shelf::load_from(base.clone());
        assert!(shelf.remove(FIRST).is_err());
        let file = shelf.add("Colab");
        write_whole(&shelf.path(&file), "escenas").unwrap();
        shelf.remove(&file).unwrap();
        assert_eq!(shelf.entries().len(), 1);
        assert_eq!(std::fs::read_to_string(base.join("colecciones/eliminada-1.txt")).unwrap(), "escenas");
        // And it does not come back by itself.
        assert_eq!(Shelf::load_from(base.clone()).entries().len(), 1);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn without_the_list_the_files_are_found() {
        let base = folder("perdida");
        let mut shelf = Shelf::load_from(base.clone());
        let file = shelf.add("Colab");
        write_whole(&shelf.path(&file), "{}").unwrap();
        write_whole(&shelf.path(FIRST), "{}").unwrap();
        std::fs::write(base.join(LIST), "{ roto").unwrap();
        let found = Shelf::load_from(base.clone());
        assert_eq!(found.entries().iter().map(|entry| entry.file.as_str()).collect::<Vec<_>>(), [FIRST, &file]);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn nothing_outside_the_data_folder() {
        let base = folder("dentro");
        let list = r#"{"collections":[{"file":"../../ajeno.json","name":"a"},{"file":"colecciones/../x.json","name":"b"},
            {"file":"C:/x.json","name":"c"},{"file":"colecciones/3.json","name":"d"},{"file":"colecciones/3.json","name":"e"}]}"#;
        std::fs::write(base.join(LIST), list).unwrap();
        assert_eq!(names(&Shelf::load_from(base.clone())), ["d"]);
        let _ = std::fs::remove_dir_all(base);
    }
}
