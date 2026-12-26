use super::*;

fn temporary(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "rfiles-{label}-{}-{:?}", std::process::id(), std::thread::current().id()
    ));
    fs::create_dir(&path).unwrap();
    path
}

fn run(task: Task, id: u64) -> TaskResult {
    let (sender, receiver) = std::sync::mpsc::channel();
    let (wake, _reader) = std::os::unix::net::UnixStream::pair().unwrap();
    spawn_task(sender, wake, id, task);
    receiver.recv().unwrap()
}

#[test]
fn batch_failure_records_undo_for_49_files() {
    let base = temporary("batch-e2e");
    let from = base.join("from");
    let to = base.join("to");
    fs::create_dir(&from).unwrap();
    fs::create_dir(&to).unwrap();
    let paths: Vec<_> = (0..100).map(|index| from.join(format!("{index:03}"))).collect();
    for path in &paths { fs::write(path, b"content").unwrap(); }
    fs::write(to.join("049"), b"do not replace").unwrap();
    let completed = run(Task::Transfer { paths: paths.clone(), dest: to.clone(), cut: false }, 1);
    assert!(completed.result.is_err());
    let undo = completed.undo.expect("partial successes must be undoable");
    let UndoOp::Transfer { pairs, .. } = &undo else { panic!("wrong undo type") };
    assert_eq!(pairs.len(), 49);
    for path in &paths[..49] {
        assert_eq!(fs::read(to.join(path.file_name().unwrap())).unwrap(), b"content");
    }
    assert_eq!(fs::read(to.join("049")).unwrap(), b"do not replace");
    assert!(!to.join("050").exists());
    undo.undo().unwrap();
    for path in &paths[..49] { assert!(!to.join(path.file_name().unwrap()).exists()); }
    for path in &paths { assert_eq!(fs::read(path).unwrap(), b"content"); }
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn incomplete_tree_never_published() {
    let base = temporary("stage-e2e");
    let src = base.join("src");
    let dest = base.join("dest");
    fs::create_dir(&src).unwrap();
    fs::create_dir(&dest).unwrap();
    fs::write(src.join("good"), b"keep").unwrap();
    let _socket = std::os::unix::net::UnixListener::bind(src.join("unsupported")).unwrap();
    assert!(copy_one(&src, &dest.join("published")).is_err());
    assert!(!dest.join("published").exists());
    assert_eq!(fs::read(src.join("good")).unwrap(), b"keep");
    assert!(fs::read_dir(&dest).unwrap().any(|entry|
        entry.unwrap().file_name().to_string_lossy().starts_with(".rfiles-stage-")));
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn two_copies_race_without_replacement() {
    let base = temporary("copy-race");
    let a = base.join("a");
    let b = base.join("b");
    let dst = base.join("result");
    fs::write(&a, b"AAAA").unwrap();
    fs::write(&b, b"BBBB").unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let workers: Vec<_> = [a, b].into_iter().map(|source| {
        let dst = dst.clone();
        let barrier = barrier.clone();
        std::thread::spawn(move || { barrier.wait(); copy_one(&source, &dst) })
    }).collect();
    let results: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert!(matches!(fs::read(&dst).unwrap().as_slice(), b"AAAA" | b"BBBB"));
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn copy_undo_redo_undo_100_cycles() {
    let base = temporary("copy-cycles");
    let source = base.join("source");
    let dest = base.join("dest");
    fs::write(&source, b"cycle").unwrap();
    fs::create_dir(&dest).unwrap();
    let mut initial = run(Task::Transfer { paths: vec![source.clone()], dest: dest.clone(), cut: false }, 1);
    assert!(initial.result.is_ok());
    let mut op = initial.undo.take().unwrap();
    for index in 0..100 {
        assert!(run(Task::Undo { op: op.clone() }, 2 + index * 2).result.is_ok());
        assert!(!dest.join("source").exists());
        let mut redo = run(Task::Redo { op }, 3 + index * 2);
        assert!(redo.result.is_ok(), "{:?}", redo.result);
        op = redo.undo.take().unwrap();
        assert_eq!(fs::read(dest.join("source")).unwrap(), b"cycle");
    }
    assert!(run(Task::Undo { op }, 202).result.is_ok());
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn compress_undo_redo_refreshes_identity() {
    if Command::new("tar").arg("--version").output().is_err() { return; }
    let base = temporary("archive-cycles");
    fs::write(base.join("source"), b"keep").unwrap();
    let archive = base.join("output.tar.gz");
    let mut first = run(Task::Compress {
        dir: base.clone(), names: vec![OsString::from("source")], archive: archive.clone()
    }, 1);
    assert!(first.result.is_ok());
    let mut op = first.undo.take().unwrap();
    for index in 0..10 {
        assert!(run(Task::Undo { op: op.clone() }, 2 + index * 2).result.is_ok());
        assert!(!archive.exists());
        let mut redo = run(Task::Redo { op }, 3 + index * 2);
        assert!(redo.result.is_ok(), "{:?}", redo.result);
        op = redo.undo.take().unwrap();
        assert!(archive.is_file());
    }
    assert!(run(Task::Undo { op }, 22).result.is_ok());
    assert_eq!(fs::read(base.join("source")).unwrap(), b"keep");
    fs::remove_dir_all(base).unwrap();
}
