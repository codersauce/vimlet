#[path = "../examples/support/mod.rs"]
mod support;

use support::StringHost;
use vimlet::*;

fn run(text: &str, keys: &str) -> (StringHost, Session, EditingState) {
    let mut h = StringHost::new(text);
    let mut s = Session::new();
    let mut e = EditingState::default();
    h.keys(&mut s, &mut e, keys);
    (h, s, e)
}

#[test]
fn successful_change_and_insert_form_one_undo_group() {
    let (mut h, mut s, mut e) = run("one two", "cwhello<Esc>");
    assert_eq!(h.text, "hello two");
    assert_eq!(h.undo_groups, 1);
    h.keys(&mut s, &mut e, "u");
    assert_eq!(h.text, "one two");
    h.keys(&mut s, &mut e, "<C-r>");
    assert_eq!(h.text, "hello two");
}

#[test]
fn counted_macro_is_one_undo_group_separate_from_its_recording() {
    let original = "TODO one\nTODO two\nTODO three\nTODO four\nTODO five\nTODO six";
    let (mut h, mut s, mut e) = run(original, "qa0cw- [ ]<Esc>j0q");
    let recorded = h.text.clone();
    h.keys(&mut s, &mut e, "5@a");
    let replayed = h.text.clone();
    assert!(!replayed.contains("TODO"));
    assert_eq!(h.undo_groups, 2);
    h.keys(&mut s, &mut e, "u");
    assert_eq!(h.text, recorded);
    h.keys(&mut s, &mut e, "<C-r>");
    assert_eq!(h.text, replayed);
    h.keys(&mut s, &mut e, "uu");
    assert_eq!(h.text, original);
}

#[test]
fn canceled_macro_commits_before_the_next_user_edit() {
    let (mut h, mut s, mut e) = run("abcdef", "");
    s.registers_mut().set(
        'a',
        Register::from_keys(vec![
            Key::Char('x'),
            Key::Named("suspend".into()),
            Key::Char('x'),
        ]),
    );
    h.keys(&mut s, &mut e, "@a");
    assert_eq!(h.text, "bcdef");
    assert!(s.is_playing());
    s.cancel_playback();
    h.keys(&mut s, &mut e, "x");
    assert_eq!(h.undo_groups, 2);
    h.keys(&mut s, &mut e, "u");
    assert_eq!(h.text, "bcdef");
    h.keys(&mut s, &mut e, "u");
    assert_eq!(h.text, "abcdef");
}

#[test]
fn failed_macro_motion_closes_its_edits_and_discards_the_tail() {
    let (mut h, mut s, mut e) = run("abcdef", "");
    s.registers_mut().set(
        'a',
        Register::from_keys(vec![
            Key::Char('x'),
            Key::Char('f'),
            Key::Char('z'),
            Key::Char('x'),
        ]),
    );
    h.keys(&mut s, &mut e, "2@a");
    assert_eq!(h.text, "bcdef");
    assert_eq!(h.undo_groups, 1);
    assert!(!s.is_playing());
    h.keys(&mut s, &mut e, "u");
    assert_eq!(h.text, "abcdef");
}

#[test]
fn macro_ending_in_insert_keeps_subsequent_typing_in_its_undo_group() {
    let (mut h, mut s, mut e) = run("abc", "");
    s.registers_mut().set(
        'a',
        Register::from_keys(vec![Key::Char('i'), Key::Char('Y')]),
    );
    h.keys(&mut s, &mut e, "@aZ<Esc>");
    assert_eq!(h.text, "YZabc");
    assert_eq!(h.undo_groups, 1);
    h.keys(&mut s, &mut e, "u");
    assert_eq!(h.text, "abc");
}

#[test]
fn failed_target_never_runs_dot_insertion_tail() {
    let (mut h, mut s, mut e) = run("one x two", "cfxYES<Esc>$.");
    assert_eq!(h.text, "YES two");
    assert_eq!(e.mode(), Mode::Normal);
    assert!(s.has_last_change());
    h.keys(&mut s, &mut e, "0.");
    assert_eq!(h.text, "YES two");
}

#[test]
fn accepted_empty_insert_becomes_a_noop_repeat() {
    let (mut h, mut s, mut e) = run("abcdef", "xi<Esc>.");
    assert_eq!(h.text, "bcdef");
    h.keys(&mut s, &mut e, ".");
    assert_eq!(h.text, "bcdef");
}

#[test]
fn dot_uses_semantic_action_after_keymap_change() {
    let (mut h, mut s, mut e) = run("one two three", "dw");
    let input = Input {
        key: Key::Char('z'),
        origin: InputOrigin::Typed,
        binding: Binding::Command(Command::new(Action::Move(Motion::LineEnd), 1)),
    };
    let step = s.handle(&mut e, input, h.view());
    h.drive(&mut s, &mut e, step);
    h.keys(&mut s, &mut e, "0.");
    assert_eq!(h.text, "three");
}

#[test]
fn stale_operation_is_rejected_before_mutation() {
    let mut h = StringHost::new("abc");
    let mut s = Session::new();
    let mut e = EditingState::default();
    let Step::HostOperation(op) = s.handle(&mut e, Input::key(Key::Char('x')), h.view()) else {
        panic!()
    };
    h.text = "new draft".into();
    h.version.revision += 1;
    let result = h.execute(op);
    assert_eq!(result.outcome, HostOutcome::Rejected);
    assert_eq!(h.text, "new draft");
    assert_eq!(s.resume(&mut e, result, h.view()), Step::Consumed);
    assert!(!s.has_last_change());
}

#[test]
fn wrong_ack_does_not_consume_the_real_operation() {
    let mut h = StringHost::new("abc");
    let mut s = Session::new();
    let mut e = EditingState::default();
    let Step::HostOperation(op) = s.handle(&mut e, Input::key(Key::Char('x')), h.view()) else {
        panic!()
    };
    let result = h.execute(op);
    let mut wrong = result.clone();
    wrong.operation += 1;
    assert_eq!(
        s.resume(&mut e, wrong, h.view()),
        Step::Error(EngineError::UnexpectedResult)
    );
    assert_eq!(s.resume(&mut e, result, h.view()), Step::Consumed);
    assert_eq!(h.text, "bc");
}

#[test]
fn second_key_cannot_overtake_host_operation() {
    let h = StringHost::new("abc");
    let mut s = Session::new();
    let mut e = EditingState::default();
    assert!(matches!(
        s.handle(&mut e, Input::key(Key::Char('x')), h.view()),
        Step::HostOperation(_)
    ));
    assert_eq!(
        s.handle(&mut e, Input::key(Key::Char('i')), h.view()),
        Step::Error(EngineError::AwaitingHost)
    );
}

#[test]
fn host_adjusted_insert_is_what_dot_replays() {
    let mut h = StringHost::new("abc def");
    let mut s = Session::new();
    let mut e = EditingState::default();
    h.keys(&mut s, &mut e, "i");
    let Step::HostOperation(mut op) = s.handle(&mut e, Input::key(Key::Char('x')), h.view()) else {
        panic!()
    };
    if let OperationKind::Edit {
        replacements,
        cursor,
        ..
    } = &mut op.kind
    {
        replacements[0].text = "FILTERED".into();
        *cursor = ByteOffset(8);
    }
    let result = h.execute(op);
    s.resume(&mut e, result, h.view());
    h.keys(&mut s, &mut e, "<Esc>w.");
    assert_eq!(h.text, "FILTEREDabc FILTEREDdef");
}

#[test]
fn host_adjusted_delete_populates_actual_register() {
    let mut h = StringHost::new("abc def");
    let mut s = Session::new();
    let mut e = EditingState::default();
    let Step::HostOperation(mut op) = s.handle(&mut e, Input::key(Key::Char('x')), h.view()) else {
        panic!()
    };
    if let OperationKind::Edit { replacements, .. } = &mut op.kind {
        replacements[0].range.end = ByteOffset(3);
    }
    let result = h.execute(op);
    s.resume(&mut e, result, h.view());
    assert_eq!(s.registers().get('"').unwrap().text(), "abc");
}

#[test]
fn pending_invalid_suffix_is_consumed() {
    let (mut h, mut s, mut e) = run("abc", "d");
    assert_eq!(h.key(&mut s, &mut e, Key::Enter), Step::Consumed);
    assert!(!e.has_pending_input());
    assert_eq!(h.text, "abc");
}

#[test]
fn literal_target_bypasses_host_binding() {
    let (mut h, mut s, mut e) = run("abc", "f");
    let step = s.handle(
        &mut e,
        Input {
            key: Key::Char('c'),
            origin: InputOrigin::Typed,
            binding: Binding::Host(HostCommand {
                id: 99,
                repeatable: false,
            }),
        },
        h.view(),
    );
    h.drive(&mut s, &mut e, step);
    assert_eq!(h.cursor, ByteOffset(2));
}

#[test]
fn capability_rejection_does_not_half_enter_mode() {
    let mut h = StringHost::new("abc");
    let mut s = Session::new();
    let mut e = EditingState::new(
        Mode::Normal,
        Capabilities {
            replace: false,
            visual: false,
            visual_block: false,
        },
    );
    for key in ['v', 'V', 'R'] {
        assert_eq!(
            h.key(&mut s, &mut e, Key::Char(key)),
            Step::Error(EngineError::UnsupportedMode)
        );
        assert_eq!(e.mode(), Mode::Normal);
        assert!(!e.has_pending_input());
    }
}

#[test]
fn reset_preserves_registers_but_stops_playback_and_pending() {
    let (mut h, mut s, mut e) = run("abc", "qaxq");
    h.keys(&mut s, &mut e, "d2");
    s.lifecycle(&mut e, Lifecycle::NewDraft);
    assert_eq!(e.mode(), Mode::Insert);
    assert!(!e.has_pending_input());
    assert!(!s.is_playing());
    assert!(s.registers().get('a').is_some());
    assert!(s.has_last_change());
}

#[test]
fn macro_is_routed_through_host_and_can_suspend() {
    let mut h = StringHost::new("abc");
    let mut s = Session::new();
    s.registers_mut().set(
        'a',
        Register::from_keys(vec![Key::Char('!'), Key::Char('x')]),
    );
    let mut e = EditingState::default();
    h.keys(&mut s, &mut e, "@");
    let Step::Replay(mut input) = s.handle(&mut e, Input::key(Key::Char('a')), h.view()) else {
        panic!()
    };
    assert_eq!(input.key, Key::Char('!'));
    input.binding = Binding::Host(HostCommand {
        id: 42,
        repeatable: false,
    });
    let Step::HostOperation(op) = s.handle(&mut e, input, h.view()) else {
        panic!()
    };
    assert_eq!(
        s.next_macro_input(&e, h.version),
        Step::Error(EngineError::AwaitingHost)
    );
    let result = HostResult {
        operation: op.id,
        before: h.version,
        after: h.version,
        cursor: h.cursor,
        selection: None,
        outcome: HostOutcome::Applied {
            edits: Vec::new(),
            changed: false,
        },
    };
    assert_eq!(s.resume(&mut e, result, h.view()), Step::Consumed);
    let step = s.next_macro_input(&e, h.version);
    h.drive(&mut s, &mut e, step);
    assert_eq!(h.text, "bc");
}

#[test]
fn submission_cancels_macro_tail() {
    let mut h = StringHost::new("abc");
    let mut s = Session::new();
    let mut e = EditingState::default();
    s.registers_mut()
        .set('a', Register::from_keys(vec![Key::Enter, Key::Char('x')]));
    h.keys(&mut s, &mut e, "@");
    let Step::Replay(input) = s.handle(&mut e, Input::key(Key::Char('a')), h.view()) else {
        panic!()
    };
    assert_eq!(input.key, Key::Enter);
    s.lifecycle(&mut e, Lifecycle::NewDraft);
    h.text.clear();
    h.cursor = ByteOffset(0);
    h.version.revision += 1;
    assert_eq!(s.next_macro_input(&e, h.version), Step::Consumed);
    assert!(h.text.is_empty());
}

#[test]
fn recursive_macro_hits_a_bound() {
    let mut h = StringHost::new("abc");
    let mut s = Session::with_limits(Limits {
        macro_depth: 4,
        macro_steps: 30,
        recorded_keys: 10,
    });
    let mut e = EditingState::default();
    s.registers_mut()
        .set('a', Register::from_text("@a", Shape::Character));
    h.keys(&mut s, &mut e, "@");
    assert_eq!(
        h.key(&mut s, &mut e, Key::Char('a')),
        Step::Error(EngineError::PlaybackLimit)
    );
    assert!(!s.is_playing());
}

#[test]
fn uppercase_macro_appends_and_numeric_register_is_shared() {
    let (mut h, mut s, mut e) = run("abcdefgh", "qaxqqAlq@a");
    assert_eq!(h.text, "bdefgh");
    assert_eq!(h.cursor, ByteOffset(2));
    s.registers_mut()
        .set('0', Register::from_text("x", Shape::Character));
    h.keys(&mut s, &mut e, "@0");
    assert_eq!(h.text, "bdfgh");
    h.keys(&mut s, &mut e, "yy");
    assert_eq!(s.registers().get('0').unwrap().text(), "bdfgh\n");
}

#[test]
fn replace_backspace_recovers_original_and_repeats() {
    let (mut h, mut s, mut e) = run("abcdef ghijkl", "RXY<BS>Z<Esc>w.");
    assert_eq!(h.text, "XZcdef XZijkl");
    assert_eq!(e.mode(), Mode::Normal);
    h.keys(&mut s, &mut e, "u");
    assert_eq!(h.text, "XZcdef ghijkl");
}

#[test]
fn visual_block_change_uses_host_geometry() {
    let (h, _, e) = run("abcd\nefgh\nijkl", "<C-v>jlcX<Esc>");
    assert_eq!(h.text, "Xcd\nXgh\nijkl");
    assert_eq!(e.mode(), Mode::Normal);
}

#[test]
fn visual_enter_preserves_the_anchor_and_shape() {
    for (keys, mode, shape) in [
        ("lv<CR>", Mode::Visual, Shape::Character),
        ("lV<CR>", Mode::VisualLine, Shape::Line),
        ("l<C-v><CR>", Mode::VisualBlock, Shape::Block { width: 1 }),
    ] {
        let (host, _, state) = run("abc\n  def", keys);
        assert_eq!(state.mode(), mode);
        assert_eq!(host.cursor, ByteOffset(6));
        assert_eq!(
            host.selection,
            Some(Selection {
                anchor: ByteOffset(1),
                cursor: ByteOffset(6),
                shape,
            }),
            "{keys}"
        );
    }
}

#[test]
fn block_corner_swap_preserves_endpoint_lines_and_covers_wide_cells() {
    for (text, keys, anchor, cursor) in [
        ("abcd\nefgh", "<C-v>jlO", 1, 5),
        ("abcd\nefgh", "<C-v>jlo", 6, 0),
        ("abcdefghi\n\tx", "ll<C-v>jO", 7, 10),
        ("abcdef\n界xyz", "l<C-v>jO", 1, 7),
        ("abcdef\nxy", "4l<C-v>jO", 4, 9),
    ] {
        let (host, _, state) = run(text, keys);
        assert_eq!(state.mode(), Mode::VisualBlock);
        assert_eq!(host.cursor, ByteOffset(cursor), "{keys} on {text:?}");
        assert_eq!(
            host.selection,
            Some(Selection {
                anchor: ByteOffset(anchor),
                cursor: ByteOffset(cursor),
                shape: Shape::Block { width: 1 },
            }),
            "{keys} on {text:?}"
        );
    }
}

#[test]
fn normal_enter_remains_available_to_the_host() {
    let (mut host, mut session, mut state) = run("abc\ndef", "");
    assert_eq!(
        host.key(&mut session, &mut state, Key::Enter),
        Step::Unhandled
    );
    assert_eq!(host.cursor, ByteOffset(0));
    assert_eq!(host.selection, None);
}

#[test]
fn same_session_shares_dot_but_not_pending_mode() {
    let (mut h, mut s, mut first) = run("abc", "x");
    let mut second = EditingState::default();
    let mut other = StringHost::new("xyz");
    other.version.id = 2;
    other.keys(&mut s, &mut second, ".");
    assert_eq!(other.text, "yz");
    h.keys(&mut s, &mut first, "d");
    assert!(first.has_pending_input());
    assert!(!second.has_pending_input());
}

#[test]
fn line_undo_is_a_distinct_host_request() {
    let h = StringHost::new("abc");
    let mut s = Session::new();
    let mut e = EditingState::default();
    let Step::HostOperation(op) = s.handle(&mut e, Input::key(Key::Char('U')), h.view()) else {
        panic!()
    };
    assert!(matches!(
        op.kind,
        OperationKind::History {
            command: HistoryCommand::UndoLine,
            ..
        }
    ));
}

#[test]
fn mapped_search_target_completes_an_operator_and_replays_at_the_new_cursor() {
    let (mut host, mut session, mut state) = run("one two three", "d");
    let search = TargetRequest::Search {
        backward: false,
        repeat: false,
    };
    let step = session.handle(
        &mut state,
        Input {
            key: Key::Char('z'),
            origin: InputOrigin::Typed,
            binding: Binding::Command(Command::new(Action::Target(search), 1)),
        },
        host.view(),
    );
    let Step::HostOperation(operation) = step else {
        panic!("expected a search request")
    };
    assert!(matches!(operation.kind,OperationKind::Resolve{request,..} if request==search));
    let remembered = TargetRequest::Syntax { id: 7 };
    let result = HostResult {
        operation: operation.id,
        before: host.version,
        after: host.version,
        cursor: host.cursor,
        selection: None,
        outcome: HostOutcome::RememberedTarget {
            range: ResolvedRange::character(0, 4),
            replay: remembered,
        },
    };
    let step = session.resume(&mut state, result, host.view());
    host.drive(&mut session, &mut state, step);
    assert_eq!(host.text, "two three");
    let Step::HostOperation(operation) =
        session.handle(&mut state, Input::key(Key::Char('.')), host.view())
    else {
        panic!("expected a fresh resolution")
    };
    assert!(matches!(operation.kind,OperationKind::Resolve{request,..} if request==remembered));
    assert_eq!(operation.expected, host.version);
}

#[test]
fn moving_in_insert_starts_a_separate_undo_group() {
    let (mut host, mut session, mut state) = run("abc", "iab<Left>X<Esc>u");
    assert_eq!(host.text, "ababc");
    host.keys(&mut session, &mut state, "u");
    assert_eq!(host.text, "abc");
}

#[test]
fn suspended_dot_tail_stays_with_its_surface() {
    let (mut host, mut session, mut state) = run("abc def", "cwX<Esc>w");
    let step = session.handle(&mut state, Input::key(Key::Char('.')), host.view());
    let mut other = StringHost::new("other");
    other.version.id = 2;
    let mut other_state = EditingState::default();
    other.keys(&mut session, &mut other_state, "l");
    host.drive(&mut session, &mut state, step);
    assert_eq!(host.text, "X X");
    assert_eq!(state.mode(), Mode::Normal);
    assert_eq!(other.text, "other");
}

#[test]
fn backspace_in_replace_mode_restores_one_grapheme_from_batched_input() {
    let (mut host, mut session, mut state) = run("aβcd", "R");
    host.key(&mut session, &mut state, Key::Text("X👩‍💻".into()));
    host.key(&mut session, &mut state, Key::Backspace);
    assert_eq!(host.text, "Xβcd");
    host.key(&mut session, &mut state, Key::Backspace);
    assert_eq!(host.text, "aβcd");
}

#[test]
fn host_macro_keys_share_one_budget_across_counts_and_nested_calls() {
    let mut playback = MacroPlayback::with_limits(Limits {
        macro_steps: 4,
        ..Limits::default()
    });
    playback.push(vec![1, 2], 2).unwrap();
    assert_eq!(playback.next_key().unwrap(), Some(1));
    playback.push(vec![3], 2).unwrap();
    assert_eq!(playback.next_key().unwrap(), Some(3));
    assert_eq!(playback.next_key().unwrap(), Some(3));
    assert_eq!(playback.next_key().unwrap(), Some(2));
    assert_eq!(playback.next_key(), Err(EngineError::PlaybackLimit));
    assert!(!playback.is_playing());
    playback.push(vec![4], 1).unwrap();
    assert_eq!(playback.next_key().unwrap(), Some(4));
    assert_eq!(playback.next_key().unwrap(), None);
}

#[test]
fn host_recorded_keys_append_and_play_through_the_shared_register() {
    let mut session = Session::new();
    let mut state = EditingState::default();
    assert_eq!(
        state.macro_binding(&Key::Char('@'), 3),
        Some(MacroBinding::AwaitingRegister)
    );
    assert_eq!(
        state.macro_binding(&Key::Char('a'), 0),
        Some(MacroBinding::Play {
            register: 'a',
            count: 3
        })
    );
    session.start_recording('a').unwrap();
    session.record_key(&Key::Named("<A-x>".into())).unwrap();
    session.finish_recording();
    session.start_recording('A').unwrap();
    session.record_key(&Key::Text("λ".into())).unwrap();
    session.finish_recording();
    let keys = vec![Key::Named("<A-x>".into()), Key::Text("λ".into())];
    assert_eq!(session.macro_keys('a'), Some(keys.clone()));
    assert_eq!(session.macro_keys('@'), Some(keys));
}

#[test]
fn externally_committed_change_replaces_the_previous_dot_recipe() {
    let (host, mut session, mut state) = run("abc", "x");
    session.record_host_change(17);
    let input = Input::key(Key::Char('.'));
    state.set_count(2);
    let Step::HostOperation(op) = session.handle(&mut state, input, host.view()) else {
        panic!("expected an extension request")
    };
    assert_eq!(
        op.kind,
        OperationKind::Host {
            command: HostCommand {
                id: 17,
                repeatable: true
            },
            count: 2
        }
    );
}

#[test]
fn dot_replays_a_host_insert_edit_in_the_same_insertion() {
    let (mut host, mut session, mut state) = run("abc", "iX");
    let command = HostCommand {
        id: 11,
        repeatable: true,
    };
    let mut input = Input::key(Key::Ctrl('w'));
    input.binding = Binding::Host(command);
    let Step::HostOperation(request) = session.handle(&mut state, input, host.view()) else {
        panic!("expected host edit")
    };
    let before = host.version;
    host.text.remove(0);
    host.cursor = ByteOffset(0);
    host.version.revision += 1;
    let result = HostResult {
        operation: request.id,
        before,
        after: host.version,
        cursor: host.cursor,
        selection: None,
        outcome: HostOutcome::Applied {
            edits: vec![AppliedEdit {
                range: TextRange::new(0, 1),
                removed: "X".into(),
                inserted: String::new(),
            }],
            changed: true,
        },
    };
    assert_eq!(
        session.resume(&mut state, result, host.view()),
        Step::Consumed
    );
    host.keys(&mut session, &mut state, "<Esc>");
    let mut step = session.handle(&mut state, Input::key(Key::Char('.')), host.view());
    while let Step::HostOperation(request) = step {
        if request.kind == (OperationKind::Host { command, count: 1 }) {
            assert_eq!(host.text, "Xabc");
            return;
        }
        let result = host.execute(request);
        step = session.resume(&mut state, result, host.view());
    }
    panic!("dot ended before the host edit");
}

#[test]
fn linewise_put_after_an_unterminated_line_keeps_every_character() {
    // Hosts can store a linewise register without a final line ending.
    for (text, register, keys, expected) in [
        ("one\ntwo", "two", "jp", "one\ntwo\ntwo"),
        ("one\ntwo", "two", "j2p", "one\ntwo\ntwo\ntwo"),
        ("one\ntwo", "é", "jp", "one\ntwo\né"),
        ("one\ntwo", "two\n", "jp", "one\ntwo\ntwo"),
        ("one\ntwo", "two", "P", "two\none\ntwo"),
        ("one\ntwo", "two", "vp", "\ntwo\nne\ntwo"),
        ("one\ntwo", "two", "jVp", "one\ntwo"),
        ("one\ntwo", "two", "j<C-v>p", "one\nwo\ntwo"),
        ("one\ntwo", "two", "j<C-v>P", "one\ntwo\nwo"),
        // The whole CRLF moves in front of the new last line.
        ("one\r\ntwo", "two\r\n", "jp", "one\r\ntwo\r\ntwo"),
        ("one\r\ntwo", "two\r\n", "jVp", "one\r\ntwo"),
        ("one\r\ntwo", "two\r\n", "j<C-v>p", "one\r\nwo\r\ntwo"),
    ] {
        let mut h = StringHost::new(text);
        let mut s = Session::new();
        let mut e = EditingState::default();
        s.registers_mut()
            .set('"', Register::from_text(register, Shape::Line));
        h.keys(&mut s, &mut e, keys);
        assert_eq!(h.text, expected, "{text:?} {register:?} {keys}");
    }
}

#[test]
fn counted_delimiter_objects_reach_the_pair_around_touching_pairs() {
    for (text, cursor, keys, expected) in [
        ("((a)(b))", 5, "d2i(", "()"),
        ("((a)(b))", 5, "d2a(", ""),
        ("((a)(b))", 6, "d2i(", "()"),
        ("((a)(b))", 2, "d2i(", "()"),
        ("((a)(b))", 5, "d3i(", "((a)(b))"),
        ("(((a)(b))(c))", 6, "d2a(", "((c))"),
        ("(((a)(b))(c))", 6, "d3i(", "()"),
        ("[[a][b]]", 5, "d2i[", "[]"),
        ("[[a][b]]", 5, "d2a[", ""),
        ("{{a}{b}}", 5, "d2i{", "{}"),
        ("{{a}{b}}", 5, "d2a{", ""),
        ("<<a><b>>", 5, "d2i<", "<>"),
        ("<<a><b>>", 5, "d2a<", ""),
    ] {
        let mut h = StringHost::new(text);
        h.cursor = ByteOffset(cursor);
        h.keys(&mut Session::new(), &mut EditingState::default(), keys);
        assert_eq!(h.text, expected, "{text} at {cursor}: {keys}");
    }
}

#[test]
fn a_carriage_return_at_the_end_of_the_document_is_text() {
    assert_eq!((&"ab\r").line_end(0), 3);
    assert_eq!((&"ab\r\n").line_end(0), 2);
    assert_eq!((&"ab\r\r\n").line_end(0), 3);
    for (text, keys, expected, cursor) in [
        ("ab\r", "$", "ab\r", 2),
        ("ab\r", "D", "", 0),
        ("ab\r", "A!<Esc>", "ab\r!", 3),
        ("ab\r", "$x", "ab", 1),
        ("one\nab\r", "jdd", "one", 0),
        ("ab\r", "yyp", "ab\r\nab\r", 4),
        ("ab\r\rab\r", "yyVp", "ab\r\rab\r", 0),
        ("ab\r\n", "$", "ab\r\n", 1),
        ("ab\r\n", "D", "\r\n", 0),
        ("ab\r\n", "A!<Esc>", "ab!\r\n", 2),
    ] {
        let (h, _, _) = run(text, keys);
        assert_eq!(
            (h.text.as_str(), h.cursor.0),
            (expected, cursor),
            "{text:?} {keys}"
        );
    }
}

#[test]
fn a_carriage_return_inside_a_line_is_ordinary_text() {
    for (text, keys, expected, cursor) in [
        ("a\rbc", "l", "a\rbc", 1),
        ("a\rbc", "ll", "a\rbc", 2),
        ("a\rbc", "$hh", "a\rbc", 1),
        ("a\rbc", "$3h", "a\rbc", 0),
        ("a\rbc", "d2l", "bc", 0),
        ("a\rbc", "w", "a\rbc", 1),
        ("a\rbc", "daw", "\rbc", 0),
        ("a\rbc", "v$rx", "xxxx", 0),
        ("\rbc", "$^", "\rbc", 0),
        ("one.\rtwo. three", ")", "one.\rtwo. three", 10),
        // A CRLF stays one line ending, also after another carriage return.
        ("a\r\nbc", "ll", "a\r\nbc", 0),
        ("a\r\r\nbc", "ll", "a\r\r\nbc", 1),
        ("a\r\nbc", "vjrx", "x\r\nxc", 0),
        ("a\r\n\r\nbc", "w", "a\r\n\r\nbc", 3),
        ("one.\r\ntwo.", ")", "one.\r\ntwo.", 6),
    ] {
        let (h, _, _) = run(text, keys);
        assert_eq!(
            (h.text.as_str(), h.cursor.0),
            (expected, cursor),
            "{text:?} {keys}"
        );
    }
}

#[test]
fn a_leading_carriage_return_is_not_indentation() {
    for (text, keys, expected, cursor) in [
        // Keeping it as indentation would join it to the line feed as a CRLF.
        ("\ra\n\r", "cc!<Esc>", "!\n\r", 0),
        ("\ra\nb", "S!<Esc>", "!\nb", 0),
        ("\ra\nb", "Vc!<Esc>", "!\nb", 0),
        ("\ra", "cc!<Esc>", "!", 0),
        ("  \ra\nb", "cc!<Esc>", "  !\nb", 2),
        ("\ra\nb", "I!<Esc>", "!\ra\nb", 0),
        ("  a\r\nb", "cc!<Esc>", "  !\r\nb", 2),
    ] {
        let (h, _, _) = run(text, keys);
        assert_eq!(
            (h.text.as_str(), h.cursor.0),
            (expected, cursor),
            "{text:?} {keys}"
        );
    }
}

#[test]
fn linewise_put_leaves_the_cursor_on_the_first_nonblank() {
    for (text, keys, expected, cursor) in [
        ("  one\ntwo", "yyp", "  one\n  one\ntwo", 8),
        ("  one\ntwo", "yyP", "  one\n  one\ntwo", 2),
        ("  one\ntwo", "ddp", "two\n  one", 6),
        ("\t one\ntwo", "yy2p", "\t one\n\t one\n\t one\ntwo", 8),
        ("  one\r\ntwo", "ddp", "two\r\n  one", 7),
        // A blank line has no nonblank, so the cursor stops on its last character.
        ("   \ntwo", "yyp", "   \n   \ntwo", 6),
        ("   \ntwo", "yyjp", "   \ntwo\n   ", 10),
        ("   \ntwo", "yyjVp", "   \n   ", 6),
        ("  one\ntwo", "yyjvp", "  one\n\n  one\nwo", 9),
        ("  one\ntwo", "yyjl<C-v>p", "  one\nto\n  one", 11),
        ("  one\ntwo", "yyj<C-v>P", "  one\n  one\nwo", 8),
    ] {
        let (h, _, _) = run(text, keys);
        assert_eq!(
            (h.text.as_str(), h.cursor.0),
            (expected, cursor),
            "{text:?} {keys}"
        );
    }
}

#[test]
fn put_before_a_visual_block_goes_below_when_nothing_follows_the_block() {
    for (text, keys, expected, cursor) in [
        ("one\ntwo\n", "yyj$<C-v>P", "one\ntw\none\n", 7),
        ("one\ntwo", "yyj$<C-v>P", "one\ntw\none", 7),
        ("  one\ntwo", "yyj$<C-v>2P", "  one\ntw\n  one\n  one", 11),
        // Lines go below the first row of the block, not below the block.
        (
            "one\ntwo\nthree\nfour",
            "yyjll<C-v>jP",
            "one\ntw\none\nthee\nfour",
            7,
        ),
        // Text after the first row, or no text before it, keeps the lines above.
        ("one\nthree\ntwo", "yyjll<C-v>jP", "one\none\nthee\ntw", 4),
        ("one\na\nb", "yyj<C-v>P", "one\none\n\nb", 4),
        // A first row too short to reach the block also ends there.
        ("one\na\nabcd", "yyjjlll<C-v>kP", "one\na\none\na", 6),
        // A partly covered tab leaves spaces behind, so something still follows.
        (
            "one\na\tb\nabcdefghijk",
            "yyjjlll<C-v>khP",
            "one\none\n    b\nefghijk",
            4,
        ),
    ] {
        let (h, _, _) = run(text, keys);
        assert_eq!(
            (h.text.as_str(), h.cursor.0),
            (expected, cursor),
            "{text:?} {keys}"
        );
    }
}

#[test]
fn toggle_case_moves_past_letters_that_change_length() {
    for (text, keys, expected, cursor) in [
        ("Ⱥb", "~", "ⱥb", 3),
        ("Ⱥbc", "2~", "ⱥBc", 4),
        ("Ⱥb\ncd", "~", "ⱥb\ncd", 3),
        ("ⱥbc", "~", "Ⱥbc", 2),
        ("aⱥb", "2~", "AȺb", 3),
        // The cursor stays on the last character of the line.
        ("Ⱥ", "~", "ⱥ", 0),
        ("aȺ", "2~", "Aⱥ", 1),
        ("aȺ\ncd", "9~", "Aⱥ\ncd", 1),
        ("aȺ bȺ", "2~w.", "Aⱥ Bⱥ", 6),
        // Repeating a Visual toggle stays at the start, as the toggle itself does.
        ("aȺ bȺ c", "vl~w.", "Aⱥ Bⱥ c", 5),
    ] {
        let (h, _, _) = run(text, keys);
        assert_eq!(
            (h.text.as_str(), h.cursor.0),
            (expected, cursor),
            "{text:?} {keys}"
        );
    }
    // Letters whose other case is more than one character.
    for (text, expected, cursor) in [
        ("ŉx", "ʼNx", 3),
        ("İx", "i\u{307}x", 3),
        ("İ", "i\u{307}", 0),
    ] {
        let mut h = StringHost::new(text);
        let step = Session::new().handle(
            &mut EditingState::default(),
            Input::key(Key::Char('~')),
            h.view(),
        );
        let Step::HostOperation(operation) = step else {
            panic!("expected an edit")
        };
        let OperationKind::Edit {
            cursor: planned, ..
        } = operation.kind
        else {
            panic!("expected an edit")
        };
        // Hosts must not have to repair the requested position.
        assert_eq!(planned, ByteOffset(cursor), "{text}");
        h.execute(operation);
        assert_eq!((h.text.as_str(), h.cursor.0), (expected, cursor), "{text}");
    }
}
