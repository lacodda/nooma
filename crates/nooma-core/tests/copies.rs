//! Copies of one text are one row of an answer, end to end: read from the
//! files they are, printed by the index, folded by the one list.
//!
//! The handbook is the PDF fixture of `tests/pdf`, and a note that says what
//! its pages say, written as a person would keep it in a vault: headings,
//! a list, emphasis. Text, markup and format differ; the text is the same.

use std::path::{Path, PathBuf};

use nooma_core::{Library, hybrid};

const NOTE: &str = "\
# Espresso machine warranty

The machine is covered for **two years** from the date on the receipt. Keep the receipt and the serial number from the label under the drip tray: a claim without them is refused.

The warranty does not cover limescale. Descale the boiler once a month with a citric solution, *never* with vinegar.

# Гарантийный ремонт

Для гарантийного обслуживания кофемашины нужен кассовый чек и серийный номер. Неисправность, вызванная накипью, гарантийным случаем не считается: производитель рекомендует ежемесячную очистку бойлера лимонной кислотой.

Сервисный центр принимает заявку по телефону и назначает дату приёма в течение пяти рабочих дней.

# Repairs after the warranty

- Once the two years are over, the steam wand gasket is the part that wears first.
- A replacement gasket costs little and takes ten minutes to fit with a flat screwdriver.
";

/// Another note on the same machine, sharing its words and not its text.
const SHOPPING: &str = "\
# Buying an espresso machine

Compare the warranty before the price: two years is common, and the receipt and the serial number are what a claim needs. \
Ask whether limescale is covered - it usually is not - and how often the boiler should be descaled. \
A gasket for the steam wand should be cheap and easy to buy.
";

struct Fixture {
    _dir: tempfile::TempDir,
    folder: PathBuf,
    library: Library,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("vault");
    for sub in ["notes", "backup", "exports"] {
        std::fs::create_dir_all(folder.join(sub)).unwrap();
    }
    std::fs::write(folder.join("notes/handbook.md"), NOTE).unwrap();
    std::fs::write(folder.join("backup/handbook.md"), NOTE).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pdf/handbook.pdf"),
        folder.join("exports/handbook.pdf"),
    )
    .unwrap();
    std::fs::write(folder.join("notes/buying.md"), SHOPPING).unwrap();
    let mut library = Library::open_at(dir.path().join("store")).unwrap();
    library.add_source(&folder, Vec::new()).unwrap();
    library.update().unwrap();
    Fixture { _dir: dir, folder, library }
}

fn name(fixture: &Fixture, path: &Path) -> String {
    path.strip_prefix(&fixture.folder).unwrap().to_string_lossy().replace('\\', "/")
}

/// The note, its backup and the PDF of it are one row, which names the other
/// two places; the other note on the machine is a row of its own.
#[test]
fn a_note_its_copy_and_its_pdf_are_one_row() {
    let fixture = fixture();
    let finder = fixture.library.finder().unwrap().unwrap();
    let answer = hybrid::words(&finder, &nooma_core::Question::read("warranty receipt serial number"), 10).unwrap();

    let rows: Vec<(String, Vec<String>)> = answer
        .hits
        .iter()
        .map(|row| {
            let mut copies: Vec<String> = row.copies.iter().map(|copy| name(&fixture, &copy.path)).collect();
            copies.sort();
            (name(&fixture, &row.hit.path), copies)
        })
        .collect();
    assert_eq!(rows.len(), 2, "{rows:?}");
    let handbook = rows.iter().find(|(path, _)| path.contains("handbook")).expect("the handbook is found");
    let mut places: Vec<&str> = std::iter::once(handbook.0.as_str()).chain(handbook.1.iter().map(String::as_str)).collect();
    places.sort();
    assert_eq!(places, ["backup/handbook.md", "exports/handbook.pdf", "notes/handbook.md"]);
    assert!(rows.iter().any(|(path, copies)| path == "notes/buying.md" && copies.is_empty()));

    // The backup is the note to the byte; the PDF is the same text, read out
    // of another format, and says so.
    let row = answer.hits.iter().find(|row| !row.copies.is_empty()).unwrap();
    for copy in &row.copies {
        let pdf = copy.path.extension().is_some_and(|ext| ext == "pdf") || row.hit.path.extension().is_some_and(|ext| ext == "pdf");
        assert!(copy.likeness >= nooma_core::copies::COPY, "{copy:?}");
        if !pdf {
            assert_eq!(copy.likeness, 1.0, "{copy:?}");
        }
    }
}

/// A copy edited until it is another text leaves the row.
#[test]
fn a_copy_rewritten_is_a_row_of_its_own() {
    let fixture = fixture();
    let rewritten = "\
# Espresso machine warranty

Two years of cover, counted from the receipt. Without the receipt and the serial number there is no claim.

Limescale is never covered; citric acid every month, vinegar never.
";
    std::fs::write(fixture.folder.join("backup/handbook.md"), rewritten).unwrap();
    fixture.library.update().unwrap();
    let finder = fixture.library.finder().unwrap().unwrap();
    let answer = hybrid::words(&finder, &nooma_core::Question::read("warranty receipt serial number"), 10).unwrap();
    let backup = answer
        .hits
        .iter()
        .find(|row| name(&fixture, &row.hit.path) == "backup/handbook.md")
        .expect("the rewritten note is a row");
    assert!(backup.copies.is_empty());
}
