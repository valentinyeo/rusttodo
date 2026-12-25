use proptest::prelude::*;

use todo_cli_rs::core::config::{DockConfig, MAX_DOCK_WIDTH, MIN_DOCK_WIDTH};
use todo_cli_rs::core::dictation_core::{build_wav_16khz_mono, ApiKey, DictationState};
use todo_cli_rs::core::panel_model::{PanelMode, PanelModel};
use todo_cli_rs::core::store::{TaskIndex, TodoStore};

#[derive(Debug, Clone)]
enum Action {
    Add(String),
    Toggle(usize),
    Edit(usize, String),
    Delete(usize),
    Move(isize),
    ClearDone,
    ClearAll,
    StartCommitEdit(String),
    Scroll(isize),
}

fn action_strategy() -> impl Strategy<Value = Action> {
    prop_oneof![
        "[a-zA-Z0-9 _.,!?-]{0,40}".prop_map(Action::Add),
        (0usize..12).prop_map(Action::Toggle),
        ((0usize..12), "[a-zA-Z0-9 _-]{0,30}").prop_map(|(i, s)| Action::Edit(i, s)),
        (0usize..12).prop_map(Action::Delete),
        (-5isize..=5).prop_map(Action::Move),
        Just(Action::ClearDone),
        Just(Action::ClearAll),
        "[a-zA-Z0-9 ]{0,20}".prop_map(Action::StartCommitEdit),
        (-6isize..=6).prop_map(Action::Scroll),
    ]
}

fn assert_panel_invariants(model: &PanelModel, vis: usize) {
    let n = model.store.len();
    assert_eq!(model.order.len(), n);

    let mut seen = vec![false; n];
    let mut seen_done = false;
    for &idx in &model.order {
        assert!(idx < n, "display order index out of bounds");
        assert!(!seen[idx], "duplicate index in display order");
        seen[idx] = true;
        let done = model.store.tasks()[idx].done;
        if done {
            seen_done = true;
        } else {
            assert!(!seen_done, "active task appeared after done task");
        }
    }

    if n == 0 {
        assert_eq!(model.selected, None);
        assert_eq!(model.scroll, 0);
        assert!(!matches!(model.mode, PanelMode::Editing(_)));
    } else if let Some(sel) = model.selected {
        assert!(sel < n, "selection out of bounds: {sel} >= {n}");
    }

    let max_scroll = n.saturating_sub(vis.max(1));
    assert!(model.scroll <= max_scroll, "scroll exceeded max_scroll");

    let reparsed = TodoStore::parse(&model.store.serialize());
    assert_eq!(model.store, reparsed, "store serialize/parse lost data");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn panel_state_machine_preserves_all_invariants(
        actions in prop::collection::vec(action_strategy(), 1..40),
        vis in 1usize..8,
    ) {
        let mut model = PanelModel::default();
        for action in actions {
            match action {
                Action::Add(s) => {
                    model.add_task(&s, vis);
                }
                Action::Toggle(i) => {
                    model.toggle_task(i, vis);
                }
                Action::Edit(i, s) => {
                    if let Some(idx) = TaskIndex::from_one_based(i + 1) {
                        model.store.edit(idx, &s);
                        model.reconcile(vis);
                    }
                }
                Action::Delete(i) => {
                    model.delete_task(i, vis);
                }
                Action::Move(d) => {
                    model.move_selection(d, vis);
                }
                Action::ClearDone => {
                    let expected_open: Vec<String> = model
                        .store
                        .tasks()
                        .iter()
                        .filter(|t| !t.done)
                        .map(|t| t.text.clone())
                        .collect();
                    model.purge_done(vis);
                    let remaining: Vec<String> = model
                        .store
                        .tasks()
                        .iter()
                        .map(|t| t.text.clone())
                        .collect();
                    prop_assert_eq!(remaining, expected_open);
                }
                Action::ClearAll => {
                    model.purge_all(vis);
                }
                Action::StartCommitEdit(s) => {
                    if model.start_edit().is_some() {
                        model.commit_edit(&s, vis);
                    }
                }
                Action::Scroll(d) => {
                    model.scroll_by(d, vis);
                }
            }
            assert_panel_invariants(&model, vis);
        }
    }

    #[test]
    fn dock_config_parser_never_panics_and_stays_in_bounds(raw in ".*") {
        let cfg = DockConfig::parse(&raw);
        prop_assert!((MIN_DOCK_WIDTH..=MAX_DOCK_WIDTH).contains(&cfg.dock_width));
        prop_assert_eq!(DockConfig::parse(&cfg.serialize()), cfg);
    }

    #[test]
    fn api_key_debug_never_leaks_secret(secret in "[A-Za-z0-9_\\-]{8,64}") {
        if let Some(key) = ApiKey::parse(&secret) {
            let dbg = format!("{key:?}");
            prop_assert!(!dbg.contains(&secret));
        }
    }

    #[test]
    fn wav_header_matches_payload_length(pcm in prop::collection::vec(any::<u8>(), 0..1024)) {
        let wav = build_wav_16khz_mono(&pcm);
        prop_assert_eq!(wav.len(), 44 + pcm.len());
        let data_len = u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize;
        prop_assert_eq!(data_len, pcm.len());
    }
}

#[test]
fn exhaustive_dictation_lifecycle_transitions() {
    let states = [
        DictationState::Idle,
        DictationState::Recording,
        DictationState::Transcribing,
        DictationState::NoKey,
        DictationState::Failed,
    ];
    for s in states {
        if s != DictationState::Recording {
            assert_eq!(s.start(false), DictationState::NoKey);
            assert_eq!(s.start(true), DictationState::Recording);
        } else {
            assert_eq!(s.start(false), DictationState::Recording);
        }
        if s == DictationState::Recording {
            assert_eq!(s.stop(0), DictationState::Idle);
            assert_eq!(s.stop(20_000), DictationState::Transcribing);
        }
        if s == DictationState::Transcribing {
            assert_eq!(s.finish(true), DictationState::Idle);
            assert_eq!(s.finish(false), DictationState::Failed);
        }
    }
}
