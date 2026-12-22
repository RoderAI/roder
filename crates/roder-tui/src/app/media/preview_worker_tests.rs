use super::*;
use ratatui_image::{FontSize, picker::ProtocolType};

fn terminal() -> TerminalImages {
    TerminalImages {
        protocol: ProtocolType::Kitty,
        cell: FontSize::new(8, 16),
        tmux: false,
    }
}

#[test]
fn stale_resize_completions_do_not_replace_current_layout() {
    let (jobs, job_receiver) = mpsc::sync_channel(WORK_QUEUE);
    let (sender, results) = mpsc::sync_channel(WORK_QUEUE);
    let mut previews = ImagePreviews {
        terminal: Some(terminal()),
        worker: Some(Worker { jobs, results }),
        ..ImagePreviews::default()
    };
    previews.attach(0, [PathBuf::from("image.png")]);
    let entry = &mut previews.entries.get_mut(&0).unwrap()[0];
    entry.width = 80;
    entry.pending = true;
    assert!(
        sender
            .send(Completion {
                id: entry.id,
                width: 80,
                image: Err("obsolete result".into()),
            })
            .is_ok()
    );
    previews.update(Size::new(40, 24));
    let entry = &previews.entries[&0][0];
    assert_eq!(entry.width, 40);
    assert!(entry.pending);
    assert!(entry.error.is_none());
    assert_eq!(job_receiver.try_recv().unwrap().width, 40);
}

#[test]
fn a_stopped_worker_becomes_a_metadata_fallback_not_permanent_loading() {
    let (jobs, _job_receiver) = mpsc::sync_channel(WORK_QUEUE);
    let (sender, results) = mpsc::sync_channel(WORK_QUEUE);
    let mut previews = ImagePreviews {
        terminal: Some(terminal()),
        worker: Some(Worker { jobs, results }),
        ..ImagePreviews::default()
    };
    previews.attach(0, [PathBuf::from("image.png")]);
    previews.entries.get_mut(&0).unwrap()[0].pending = true;
    drop(sender);
    assert!(previews.update(Size::new(40, 24)));
    assert!(previews.terminal.is_none());
    assert!(!previews.entries[&0][0].pending);
    assert!(
        previews.entries[&0][0]
            .error
            .as_deref()
            .unwrap()
            .contains("worker stopped")
    );
}

#[test]
fn ordinary_tools_do_not_create_empty_image_state_or_start_workers() {
    let mut previews = ImagePreviews {
        terminal: Some(terminal()),
        ..ImagePreviews::default()
    };
    previews.attach(0, Vec::<PathBuf>::new());
    assert!(!previews.update(Size::new(80, 24)));
    assert!(previews.entries.is_empty());
    assert!(previews.worker.is_none());
}

#[test]
fn idle_worker_completion_requests_exactly_one_redraw() {
    let (jobs, _job_receiver) = mpsc::sync_channel(WORK_QUEUE);
    let (sender, results) = mpsc::sync_channel(WORK_QUEUE);
    let mut previews = ImagePreviews {
        terminal: Some(terminal()),
        worker: Some(Worker { jobs, results }),
        ..ImagePreviews::default()
    };
    previews.attach(0, [PathBuf::from("image.png")]);
    let entry = &mut previews.entries.get_mut(&0).unwrap()[0];
    entry.width = 40;
    entry.pending = true;
    assert!(
        sender
            .send(Completion {
                id: entry.id,
                width: 40,
                image: Err("decoding failed".into()),
            })
            .is_ok()
    );
    assert!(
        previews.update(Size::new(40, 24)),
        "completion must wake an otherwise idle UI"
    );
    assert!(
        !previews.update(Size::new(40, 24)),
        "an idle unchanged UI must not repaint forever"
    );
}

#[test]
fn a_height_change_reloads_pixels_without_moving_the_transcript() {
    let path =
        std::env::temp_dir().join(format!("roder-preview-height-{}.png", std::process::id()));
    ::image::RgbaImage::from_pixel(16, 64, ::image::Rgba([30, 40, 50, 255]))
        .save(&path)
        .unwrap();
    let (jobs, job_receiver) = mpsc::sync_channel(WORK_QUEUE);
    let (_sender, results) = mpsc::sync_channel(WORK_QUEUE);
    let mut previews = ImagePreviews {
        terminal: Some(terminal()),
        worker: Some(Worker { jobs, results }),
        last_frame: Size::new(40, 24),
        ..ImagePreviews::default()
    };
    previews.attach(0, [path.clone()]);
    let entry = &mut previews.entries.get_mut(&0).unwrap()[0];
    entry.set_image(image::load(&path, 40, terminal()).unwrap());
    entry.width = 40;
    let rows = entry.rows();

    assert!(!previews.update(Size::new(40, 24)));
    assert!(job_receiver.try_recv().is_err());

    assert!(previews.update(Size::new(40, 30)));
    let entry = &previews.entries[&0][0];
    assert!(entry.image.is_none() && entry.pending);
    assert_eq!(entry.rows(), rows);
    assert_eq!(job_receiver.try_recv().unwrap().width, 40);
    std::fs::remove_file(path).unwrap();
}
