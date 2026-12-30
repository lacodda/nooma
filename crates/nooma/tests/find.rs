//! `nooma source`, `nooma index`, `nooma find` and `nooma similar`, run as a
//! script would run them, without a model.
//!
//! The corpus is written here, synthetic, in English and Russian. The library
//! goes into a temporary `--store`, never the user's data directory, and the
//! commands that would load a model are pointed at an empty `--models`
//! folder: these tests are about the exact half and about what the half by
//! meaning says when it cannot answer. The real model is run in `model.rs`.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn nooma(store: &Path, models: &Path, args: &[&str]) -> Output {
    nooma_with_input(store, models, args, None)
}

fn nooma_with_input(store: &Path, models: &Path, args: &[&str], input: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nooma"));
    command.args(args).arg("--store").arg(store);
    if matches!(args.first(), Some(&"index" | &"find" | &"similar")) {
        command.arg("--models").arg(models);
    }
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().expect("the binary did not start");
    if let Some(input) = input {
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    }
    drop(child.stdin.take());
    child.wait_with_output().expect("the binary did not finish")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn json_of(output: &Output) -> serde_json::Value {
    let text = stdout(output);
    serde_json::from_str(text.trim()).unwrap_or_else(|e| {
        panic!(
            "expected one JSON document ({e}); stdout: {text}; stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

struct Fixture {
    notes: tempfile::TempDir,
    store: tempfile::TempDir,
    /// Empty: no model is on this machine, as far as these tests go.
    models: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let notes = tempfile::tempdir().unwrap();
        std::fs::write(
            notes.path().join("receipts.md"),
            "# Appliance receipts\n\n## March\n\nFiled the warranty claim for the espresso machine. Invoice INV-2025-0114.\n",
        )
        .unwrap();
        std::fs::write(notes.path().join("договоры.md"), "# Договоры\n\nДоговор поставки продлевается автоматически.\n").unwrap();
        Self {
            notes,
            store: tempfile::tempdir().unwrap(),
            models: tempfile::tempdir().unwrap(),
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        nooma(self.store.path(), self.models.path(), args)
    }

    fn run_with_input(&self, args: &[&str], input: &str) -> Output {
        nooma_with_input(self.store.path(), self.models.path(), args, Some(input))
    }

    fn added(self) -> Self {
        let output = self.run(&["source", "add", self.notes.path().to_str().unwrap()]);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        self
    }

    /// The notes with these PDFs from the core's fixtures beside them.
    fn with_pdfs(self, names: &[&str]) -> Self {
        self.with_fixtures("pdf", names)
    }

    /// The notes with these files from the core's fixtures of the other
    /// formats beside them: Word documents, books, encodings.
    fn with_formats(self, names: &[&str]) -> Self {
        self.with_fixtures("formats", names)
    }

    fn with_fixtures(self, folder: &str, names: &[&str]) -> Self {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../nooma-core/tests").join(folder);
        for name in names {
            let file = Path::new(name).file_name().unwrap();
            std::fs::copy(fixtures.join(name), self.notes.path().join(file)).unwrap();
        }
        self
    }
}

#[test]
fn a_pdf_is_listed_at_its_page() {
    let fixture = Fixture::new().with_pdfs(&["handbook.pdf", "scan.pdf"]).added();
    let index = stdout(&fixture.run(&["index"]));
    assert!(index.contains("no text in ") && index.contains("scan.pdf - a scan?"), "{index}");

    let json = json_of(&fixture.run(&["find", "gasket", "--json"]));
    assert_eq!(json["hits"][0]["kind"], "pdf");
    assert_eq!(json["hits"][0]["page"], 3);
    assert_eq!(json["hits"][0]["headings"], serde_json::json!(["Repairs"]));

    let text = stdout(&fixture.run(&["find", "gasket"]));
    assert!(text.starts_with("handbook · Repairs (words)"), "{text}");
    assert!(text.contains("handbook.pdf · p. 3"), "{text}");
}

#[test]
fn a_word_document_and_a_book_are_listed_by_their_files_under_their_headings() {
    let fixture = Fixture::new().with_formats(&["lease.docx", "book.epub"]).added();
    fixture.run(&["index"]);

    let json = json_of(&fixture.run(&["find", "ceramic tiles", "--json"]));
    assert_eq!(json["hits"][0]["kind"], "docx");
    assert_eq!(json["hits"][0]["headings"], serde_json::json!(["Terms"]));
    let text = stdout(&fixture.run(&["find", "ceramic tiles"]));
    assert!(text.starts_with("lease · Terms (words)"), "{text}");
    let place = text.lines().nth(1).unwrap();
    assert!(place.trim_end().ends_with("lease.docx"), "the file alone, no line: {place:?}");

    let text = stdout(&fixture.run(&["find", "fog horn"]));
    assert!(
        text.starts_with("The Lighthouse Keeper\u{2019}s Notebook · Winter on the cape › The fog signal (words)"),
        "{text}"
    );
    assert!(text.lines().nth(1).unwrap().trim_end().ends_with("book.epub"), "{text}");
}

#[test]
fn index_says_which_encodings_it_guessed() {
    let fixture = Fixture::new()
        .with_formats(&["encodings/windows-1251.txt", "encodings/koi8-r.txt", "encodings/ibm866.txt"])
        .added();
    let index = stdout(&fixture.run(&["index"]));
    assert!(index.contains("3 files are not UTF-8, read in a guessed encoding: "), "{index}");
    assert!(index.contains("windows-1251 1") && index.contains("IBM866 1"), "{index}");
    assert!(stdout(&fixture.run(&["find", "сторож обходит"])).contains("windows-1251.txt"));
}

#[test]
fn find_refreshes_first_and_prints_json() {
    let fixture = Fixture::new().added();
    let output = fixture.run(&["find", "warranties", "--json"]);
    assert!(output.status.success());
    let json = json_of(&output);
    assert_eq!(json["refreshed"], true);
    assert!(json["indexed_at"].is_i64());
    assert_eq!(json["all_words"], true);
    let hits = json["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["title"], "Appliance receipts");
    assert_eq!(hits[0]["words"]["rank"], 1);
    assert_eq!(hits[0]["words"]["share"], 1.0);
    assert_eq!(hits[0]["meaning"], serde_json::Value::Null, "no model, so the words alone");
    assert!(hits[0]["modified"].is_i64());
    assert_eq!(hits[0]["headings"], serde_json::json!(["Appliance receipts", "March"]));
    let fragment = hits[0]["fragment"].as_str().unwrap();
    let [start, end] = [&hits[0]["highlights"][0][0], &hits[0]["highlights"][0][1]].map(|v| v.as_u64().unwrap() as usize);
    assert_eq!(&fragment[start..end], "warranty");
}

#[test]
fn find_stems_russian_on_the_command_line() {
    let fixture = Fixture::new().added();
    let json = json_of(&fixture.run(&["find", "договоров", "--json"]));
    assert_eq!(json["hits"][0]["title"], "Договоры");
}

#[test]
fn no_refresh_answers_from_what_is_stored() {
    let fixture = Fixture::new().added();
    let json = json_of(&fixture.run(&["find", "espresso", "--no-refresh", "--json"]));
    assert_eq!(json["refreshed"], false);
    assert!(json["hits"].as_array().unwrap().is_empty(), "nothing was indexed yet");
    assert!(fixture.run(&["index"]).status.success());
    let json = json_of(&fixture.run(&["find", "espresso", "--no-refresh", "--json"]));
    assert_eq!(json["hits"].as_array().unwrap().len(), 1);
}

#[test]
fn index_reports_what_it_did() {
    let fixture = Fixture::new().added();
    let json = json_of(&fixture.run(&["index", "--json"]));
    assert_eq!(json["documents"], 2);
    assert_eq!(json["indexed"], 2);
    let again = json_of(&fixture.run(&["index", "--json"]));
    assert_eq!(again["indexed"], 0);
}

/// Without the model, everything exact works as before, and each command
/// says how to get the other half rather than leaving it out in silence.
#[test]
fn without_the_model_find_answers_exactly_and_says_how_to_get_meaning() {
    let fixture = Fixture::new().added();
    let json = json_of(&fixture.run(&["find", "warranty", "--json"]));
    assert_eq!(json["hits"].as_array().unwrap().len(), 1);
    assert_eq!(json["meaning"]["state"], "no-model");
    assert_eq!(json["meaning"]["model"], "multilingual-e5-small");

    let report = fixture.run(&["find", "warranty"]);
    assert!(report.status.success());
    let text = stdout(&report);
    assert!(text.starts_with("Appliance receipts · March (words)"), "{text}");
    assert!(text.contains("nooma model fetch"), "{text}");
    assert!(!text.contains("meaning 0."), "nothing by meaning without a model: {text}");
}

/// When no document holds every word, the list is the documents holding
/// some, and both the report and the JSON say so rather than passing them
/// off as matches.
#[test]
fn find_says_when_its_hits_hold_only_some_of_the_words() {
    let fixture = Fixture::new().added();
    let json = json_of(&fixture.run(&["find", "warranty zeppelin", "--json"]));
    assert_eq!(json["all_words"], false);
    assert_eq!(json["hits"][0]["words"]["share"], 0.5);
    let text = stdout(&fixture.run(&["find", "warranty zeppelin"]));
    assert!(text.starts_with("no document holds every word of \"warranty zeppelin\""), "{text}");
    assert!(text.contains("(some words)"), "{text}");
}

#[test]
fn without_the_model_index_reads_the_words_and_says_how_to_get_meaning() {
    let fixture = Fixture::new().added();
    let json = json_of(&fixture.run(&["index", "--json"]));
    assert_eq!(json["documents"], 2);
    assert_eq!(json["vectors"], serde_json::Value::Null);
    let again = fixture.run(&["index"]);
    assert!(stdout(&again).contains("nooma model fetch"), "{}", stdout(&again));
}

/// A passage has only the half by meaning to answer it, so without the model
/// there is no answer - and the command fails saying why.
#[test]
fn similar_without_the_model_fails_saying_what_is_missing() {
    let fixture = Fixture::new().added();
    let example = fixture.notes.path().join("receipts.md");
    let output = fixture.run(&["similar", example.to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("nooma model fetch"));
}

#[test]
fn similar_refuses_an_empty_passage() {
    let fixture = Fixture::new().added();
    let output = fixture.run_with_input(&["similar", "-"], "  \n\t\n");
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("passage is empty"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn index_without_sources_says_what_to_do() {
    let fixture = Fixture::new();
    let output = fixture.run(&["index"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("nooma source add"));
}

#[test]
fn source_list_and_remove() {
    let fixture = Fixture::new().added();
    let listed = json_of(&fixture.run(&["source", "list", "--json"]));
    assert_eq!(listed["sources"].as_array().unwrap().len(), 1);
    assert_eq!(listed["indexed_at"], serde_json::Value::Null);

    let again = fixture.run(&["source", "add", fixture.notes.path().to_str().unwrap()]);
    assert!(!again.status.success(), "the same folder twice overlaps itself");

    assert!(fixture.run(&["source", "remove", fixture.notes.path().to_str().unwrap()]).status.success());
    let listed = json_of(&fixture.run(&["source", "list", "--json"]));
    assert!(listed["sources"].as_array().unwrap().is_empty());
}

/// Every field a `--json` command prints is named on the reference page, so
/// a new field cannot ship undocumented.
#[test]
fn the_reference_page_documents_the_fields_that_are_printed() {
    let reference = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/src/content/docs/reference/find.md");
    let page = std::fs::read_to_string(&reference).unwrap_or_else(|e| panic!("{}: {e}", reference.display()));
    // A PDF among the notes, so the fields only a PDF's hit carries are
    // printed too, and a text whose encoding is guessed, so the report names
    // one.
    let fixture = Fixture::new()
        .with_pdfs(&["handbook.pdf"])
        .with_formats(&["encodings/windows-1251.txt"])
        .added();
    fixture.run(&["saved", "add", "Warranties", "warranty"]);
    for args in [
        vec!["index", "--json"],
        vec!["source", "list", "--json"],
        vec!["find", "warranty", "--json"],
        vec!["saved", "--json"],
    ] {
        let printed = json_of(&fixture.run(&args));
        assert!(printed.is_object(), "every --json prints one object");
        let mut fields = Vec::new();
        keys(&printed, &mut fields);
        for field in fields {
            assert!(
                page.contains(&format!("`{field}`")),
                "`nooma {args:?}` prints `{field}`, which the reference page does not mention"
            );
        }
    }
}

/// Every key of every object in a JSON document, however deep.
fn keys(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(object) => {
            for (key, value) in object {
                out.push(key.clone());
                keys(value, out);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                keys(item, out);
            }
        }
        _ => {}
    }
}

#[test]
fn operators_narrow_and_an_empty_query_lists_what_changed_last() {
    let fixture = Fixture::new().added();
    std::fs::write(fixture.notes.path().join("warranty.txt"), "The warranty of the kettle.\n").unwrap();
    let paths = |args: &[&str]| -> Vec<String> {
        let found = json_of(&fixture.run(args));
        let hits = found["hits"].as_array().unwrap();
        hits.iter()
            .map(|hit| Path::new(hit["path"].as_str().unwrap()).file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(paths(&["find", "warranty type:txt", "--json"]), ["warranty.txt"]);
    assert_eq!(paths(&["find", "-kettle warranty", "--json"]), ["receipts.md"]);
    assert_eq!(paths(&["find", "date:today", "--json"]).len(), 3);
    assert_eq!(paths(&["find", "date:<2020", "--json"]).len(), 0);

    // What is like a document only the vectors know: without them it is said
    // which document was meant, and what is missing.
    let like = stdout(&fixture.run(&["find", "like:receipts"]));
    assert!(
        like.contains("nothing found like") && like.contains("receipts.md") && like.contains("model fetch"),
        "{like}"
    );
    assert!(stdout(&fixture.run(&["find", "like:nobody"])).contains("no document here is called nobody"));
    let named = json_of(&fixture.run(&["find", "like:receipts", "--json"]));
    assert!(named["like"][0].as_str().unwrap().ends_with("receipts.md"));

    let text = stdout(&fixture.run(&["find"]));
    assert!(text.contains("Appliance receipts (changed 20"), "{text}");
    assert!(!text.contains("model fetch"), "nothing was looked for, so nothing is missing: {text}");
}

#[test]
fn a_search_is_kept_under_a_name_and_says_what_is_new() {
    let fixture = Fixture::new().added();
    assert!(stdout(&fixture.run(&["saved"])).contains("no saved searches"));
    assert!(fixture.run(&["saved", "add", "Warranties", "warranty type:md"]).status.success());
    let listed = stdout(&fixture.run(&["saved"]));
    assert!(listed.contains("Warranties (1 found)") && listed.contains("warranty type:md"), "{listed}");

    // A file changed after the search was kept is new in it, until it is
    // opened.
    let note = fixture.notes.path().join("later.md");
    std::fs::write(&note, "# Later\n\nAnother warranty.\n").unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options().write(true).open(&note).unwrap().set_modified(later).unwrap();
    let kept = json_of(&fixture.run(&["saved", "--json"]));
    assert_eq!((kept["saved"][0]["found"].as_u64(), kept["saved"][0]["new"].as_u64()), (Some(2), Some(1)));
    let opened = json_of(&fixture.run(&["find", "--saved", "warranties", "--json"]));
    assert_eq!(opened["query"], "warranty type:md");
    assert_eq!(opened["hits"].as_array().unwrap().len(), 2);

    let missing = fixture.run(&["find", "--saved", "Leases"]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("there are Warranties"));
    assert!(fixture.run(&["saved", "remove", "Warranties"]).status.success());
    assert!(!fixture.run(&["saved", "remove", "Warranties"]).status.success());
}
