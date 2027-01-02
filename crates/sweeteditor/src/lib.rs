pub mod document;
pub mod editor;
pub mod measurer;
pub mod protocol;
pub mod types;

pub use document::Document;
pub use editor::Editor;
pub use measurer::{FixedMonospaceMeasurer, TextMeasurer};
pub use protocol::ProtocolError;
pub use types::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_and_editor_full_wire_roundtrip() {
        let mut measurer = FixedMonospaceMeasurer::default();
        let mut editor = Editor::new(&EditorOptions::default(), &mut measurer);

        let doc = Document::from_utf8("fn main() {\n    // 你好世界\n    println!(\"yare\");\n}\n");
        assert_eq!(doc.line_count(), 5);

        let res = editor.set_document(doc, &mut measurer).unwrap();
        assert!(res.needs_redraw);

        editor.set_viewport(800, 600, &mut measurer).unwrap();
        editor.set_tab_size(4, &mut measurer).unwrap();
        editor.set_gutter_sticky(true).unwrap();

        // Register styles and apply batch spans
        editor
            .register_batch_text_styles(&[
                (
                    1,
                    TextStyle {
                        color: 0xFFC678DD_u32 as i32,
                        background_color: 0,
                        font_style: FONT_STYLE_BOLD,
                    },
                ),
                (
                    2,
                    TextStyle {
                        color: 0xFF5C6370_u32 as i32,
                        background_color: 0,
                        font_style: FONT_STYLE_ITALIC,
                    },
                ),
            ])
            .unwrap();

        editor
            .set_batch_line_spans(
                SpanLayer::Syntax,
                &[
                    (
                        0,
                        vec![StyleSpan {
                            column: 0,
                            length: 2,
                            style_id: 1,
                        }],
                    ),
                    (
                        1,
                        vec![StyleSpan {
                            column: 4,
                            length: 7,
                            style_id: 2,
                        }],
                    ),
                ],
            )
            .unwrap();

        // Decode layout metrics, scroll metrics, and render model (strictly asserting zero trailing bytes)
        let metrics = editor.layout_metrics().unwrap();
        assert!((metrics.font_height - 18.0).abs() < 0.01);
        assert!((metrics.font_ascent - 14.0).abs() < 0.01);

        let scroll = editor.scroll_metrics().unwrap();
        assert_eq!(scroll.viewport_size.width, 800.0);

        let model = editor.build_render_model(&mut measurer).unwrap();
        assert!(model.lines.len() >= 4);
        assert!(model.lines[0].runs.iter().any(|r| r.text == "fn" && r.style.color == 0xFFC678DD_u32 as i32));

        // Editing, undo, redo
        editor.goto_position(0, 0, &mut measurer).unwrap();
        let edit_res = editor.insert_text("// header\n", &mut measurer).unwrap();
        assert!(!edit_res.text_changes.is_empty());
        assert!(editor.document().unwrap().text_utf8().starts_with("// header\nfn main()"));
        assert!(editor.can_undo());

        editor.undo(&mut measurer).unwrap();
        assert!(editor.document().unwrap().text_utf8().starts_with("fn main()"));
        assert!(editor.can_redo());

        editor.redo(&mut measurer).unwrap();
        assert!(editor.document().unwrap().text_utf8().starts_with("// header\n"));

        // Search & replace
        editor
            .search("yare", &SearchOptions::default(), &mut measurer)
            .unwrap();
        let state = editor.search_state().unwrap();
        assert_eq!(state.status, SearchStatus::Ready);
        assert_eq!(state.match_count, 1);

        editor
            .replace_current_search_match("YARE_REMOTE", &mut measurer)
            .unwrap();
        assert!(editor.document().unwrap().text_utf8().contains("YARE_REMOTE"));
        editor.clear_search().unwrap();

        // Gesture event decoding
        let gesture = GestureEvent::mouse(GestureEventType::MouseDown, 100.0, 25.0, MODIFIER_NONE);
        let g_res = editor.handle_gesture_event(&gesture, &mut measurer).unwrap();
        assert!(g_res.handled);

        // Selection range query
        assert!(editor.selection_range().is_none());
        editor.select_all(&mut measurer).unwrap();
        let sel = editor.selection_range().expect("select_all should yield a selection range");
        assert_eq!(sel.start, TextPosition { line: 0, column: 0 });
        assert!(sel.end.line >= 4);
    }

    #[test]
    fn custom_fold_display_supports_prefix_truncation_placeholder_and_optional_tail_projection() {
        let mut measurer = FixedMonospaceMeasurer::default();
        let mut editor = Editor::new(&EditorOptions::default(), &mut measurer);
        let src = "import java.lang.String;\nimport java.util.List;\nclass App {\n    void run() {}\n}\n";
        let doc = Document::from_utf8(src);
        editor.set_document(doc, &mut measurer).unwrap();
        editor.set_viewport(800, 600, &mut measurer).unwrap();
        editor.set_tab_size(4, &mut measurer).unwrap();
        editor
            .register_batch_text_styles(&[
                (
                    1,
                    TextStyle {
                        color: 0xFFC678DD_u32 as i32,
                        background_color: 0,
                        font_style: FONT_STYLE_BOLD,
                    },
                ),
                (
                    2,
                    TextStyle {
                        color: 0xFF98C379_u32 as i32,
                        background_color: 0,
                        font_style: FONT_STYLE_NORMAL,
                    },
                ),
            ])
            .unwrap();
        editor
            .set_batch_line_spans(
                SpanLayer::Syntax,
                &[(
                    0,
                    vec![
                        StyleSpan {
                            column: 0,
                            length: 6,
                            style_id: 1,
                        },
                        StyleSpan {
                            column: 7,
                            length: 16,
                            style_id: 2,
                        },
                    ],
                )],
            )
            .unwrap();

        // 1. Prefix truncation with tail hidden (`import` kept with keyword highlight + default ellipsis)
        //    and default tail projection on class block (`end_column = None` projects `}` inline).
        editor
            .set_fold_regions(&[
                FoldRegion::new(0, 1)
                    .with_start_column(6)
                    .with_tail_hidden()
                    .with_collapsed(true),
                FoldRegion::new(2, 4)
                    .with_collapsed_text("...")
                    .with_collapsed(true),
            ])
            .unwrap();

        assert!(editor.is_line_visible(0));
        assert!(!editor.is_line_visible(1));
        assert!(editor.is_line_visible(2));
        assert!(!editor.is_line_visible(3));
        assert!(!editor.is_line_visible(4));

        let model = editor.build_render_model(&mut measurer).unwrap();
        let line0 = model
            .lines
            .iter()
            .find(|l| l.logical_line == 0)
            .expect("line 0 should render");
        let line0_source_text: String = line0
            .runs
            .iter()
            .filter(|r| r.run_type != VisualRunType::FoldPlaceholder)
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(
            line0_source_text, "import",
            "collapsed import line should only keep `import` prefix, got runs={:?}",
            line0.runs
        );
        assert!(
            line0
                .runs
                .iter()
                .any(|r| r.text == "import" && r.style.color == 0xFFC678DD_u32 as i32),
            "truncated prefix must preserve syntax highlight color"
        );
        let placeholder0 = line0
            .runs
            .iter()
            .find(|r| r.run_type == VisualRunType::FoldPlaceholder)
            .expect("line 0 fold placeholder");
        assert!(placeholder0.text.contains('…'));

        // Caret placed inside the hidden suffix or hidden line clamps to visible prefix col 6
        editor.goto_position(0, 18, &mut measurer).unwrap();
        assert_eq!(editor.cursor_position(), TextPosition { line: 0, column: 6 });
        editor.goto_position(1, 5, &mut measurer).unwrap();
        assert_eq!(editor.cursor_position(), TextPosition { line: 0, column: 6 });

        // Class block with default `end_column = None` (`-1`) and `collapsed_text = "..."` projects `}` inline
        let line2 = model
            .lines
            .iter()
            .find(|l| l.logical_line == 2)
            .expect("line 2 should render");
        let placeholder2 = line2
            .runs
            .iter()
            .find(|r| r.run_type == VisualRunType::FoldPlaceholder)
            .expect("line 2 fold placeholder");
        assert_eq!(placeholder2.text, "...");
        let line2_source_text: String = line2
            .runs
            .iter()
            .filter(|r| r.run_type != VisualRunType::FoldPlaceholder)
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(line2_source_text, "class App {}");

        // 2. Full-line replacement (`start_column = Some(0)` + `with_tail_hidden()` + `collapsed_text = "import ..."`)
        editor
            .set_fold_regions(&[FoldRegion::new(0, 1)
                .with_start_column(0)
                .with_tail_hidden()
                .with_collapsed_text("import ...")
                .with_collapsed(true)])
            .unwrap();
        let model2 = editor.build_render_model(&mut measurer).unwrap();
        let line0_replaced = model2
            .lines
            .iter()
            .find(|l| l.logical_line == 0)
            .expect("line 0 should render");
        let non_placeholder_text: String = line0_replaced
            .runs
            .iter()
            .filter(|r| r.run_type != VisualRunType::FoldPlaceholder)
            .map(|r| r.text.as_str())
            .collect();
        assert!(
            non_placeholder_text.is_empty(),
            "start_column=0 should hide all original text on start_line, got {non_placeholder_text:?}"
        );
        let replaced_pill = line0_replaced
            .runs
            .iter()
            .find(|r| r.run_type == VisualRunType::FoldPlaceholder)
            .expect("custom import placeholder");
        assert_eq!(replaced_pill.text, "import ...");

        // Clicking the custom placeholder unfolds back to show both import lines
        let click_x = replaced_pill.x + replaced_pill.width * 0.5;
        let click_y = replaced_pill.y - 4.0;
        let down = GestureEvent::mouse(GestureEventType::MouseDown, click_x, click_y, MODIFIER_NONE);
        let up = GestureEvent::mouse(GestureEventType::MouseUp, click_x, click_y, MODIFIER_NONE);
        let _ = editor.handle_gesture_event(&down, &mut measurer).unwrap();
        let _ = editor.handle_gesture_event(&up, &mut measurer).unwrap();
        assert!(
            editor.is_line_visible(1),
            "clicking custom fold placeholder should unfold line 1"
        );
    }

    #[test]
    fn inlay_hints_and_document_highlights_render_in_model() {
        let mut measurer = FixedMonospaceMeasurer::default();
        let mut editor = Editor::new(&EditorOptions::default(), &mut measurer);
        let doc = Document::from_utf8("let count = 42;\nprintln!(\"{count}\");\n");
        editor.set_document(doc, &mut measurer).unwrap();
        editor.set_viewport(800, 400, &mut measurer).unwrap();
        editor
            .set_range_effect_styles(&EditorRangeEffectStyles {
                document_highlight_read: RangeEffectStyle {
                    background_color: 0x403B82F6_u32 as i32,
                    ..Default::default()
                },
                document_highlight_write: RangeEffectStyle {
                    background_color: 0x48D97706_u32 as i32,
                    ..Default::default()
                },
                ..Default::default()
            })
            .unwrap();

        editor
            .set_batch_line_inlay_hints(&[(0, vec![InlayHint::text(9, ": usize")])], &mut measurer)
            .unwrap();
        editor
            .set_batch_line_document_highlights(&[
                (
                    0,
                    vec![DocumentHighlight {
                        column: 4,
                        length: 5,
                        kind: DocumentHighlightKind::Write,
                    }],
                ),
                (
                    1,
                    vec![DocumentHighlight {
                        column: 11,
                        length: 5,
                        kind: DocumentHighlightKind::Read,
                    }],
                ),
            ])
            .unwrap();

        let model = editor.build_render_model(&mut measurer).unwrap();
        let line0 = model
            .lines
            .iter()
            .find(|l| l.logical_line == 0)
            .expect("line 0");
        assert!(
            line0
                .runs
                .iter()
                .any(|r| r.run_type == VisualRunType::InlayHint && r.text == ": usize"),
            "expected InlayHint run `: usize`, got {:?}",
            line0.runs
        );
        assert!(
            model
                .range_effects
                .iter()
                .any(|e| e.kind == RangeEffectKind::DocumentHighlightWrite),
            "expected DocumentHighlightWrite range effect"
        );
        assert!(
            model
                .range_effects
                .iter()
                .any(|e| e.kind == RangeEffectKind::DocumentHighlightRead),
            "expected DocumentHighlightRead range effect"
        );

        editor.clear_inlay_hints(&mut measurer).unwrap();
        editor.clear_document_highlights().unwrap();
        let cleared = editor.build_render_model(&mut measurer).unwrap();
        assert!(
            !cleared.lines[0]
                .runs
                .iter()
                .any(|r| r.run_type == VisualRunType::InlayHint)
        );
        assert!(
            !cleared.range_effects.iter().any(|e| matches!(
                e.kind,
                RangeEffectKind::DocumentHighlightRead | RangeEffectKind::DocumentHighlightWrite
            ))
        );
    }

    #[test]
    fn links_codelens_and_snippet_linked_editing_work_end_to_end() {
        let mut measurer = FixedMonospaceMeasurer::default();
        let mut editor = Editor::new(&EditorOptions::default(), &mut measurer);
        let doc = Document::from_utf8("// see https://example.com\nfn\n");
        editor.set_document(doc, &mut measurer).unwrap();
        editor.set_viewport(800, 400, &mut measurer).unwrap();

        // 1. Document Links (`LinkSpan` + `VisualRunType::Link` + `link_target_at`)
        editor
            .set_batch_line_links(&[(
                0,
                vec![LinkSpan {
                    column: 7,
                    length: 19,
                    target: "https://example.com".into(),
                }],
            )])
            .unwrap();
        assert_eq!(
            editor.link_target_at(0, 10).as_deref(),
            Some("https://example.com")
        );
        assert_eq!(editor.link_target_at(0, 0), None);
        let link_model = editor.build_render_model(&mut measurer).unwrap();
        assert!(
            link_model
                .lines
                .iter()
                .flat_map(|l| l.runs.iter())
                .any(|r| r.run_type == VisualRunType::Link),
            "expected VisualRunType::Link in render model"
        );
        editor.clear_links().unwrap();
        assert_eq!(editor.link_target_at(0, 10), None);

        // 2. CodeLens (`CodeLensItem` + `VisualRunType::CodeLens`)
        editor
            .set_batch_line_codelens(
                &[(
                    1,
                    vec![CodeLensItem {
                        column: 0,
                        command_id: 1,
                        text: "Run Test".into(),
                    }],
                )],
                &mut measurer,
            )
            .unwrap();
        let lens_model = editor.build_render_model(&mut measurer).unwrap();
        assert!(
            lens_model
                .lines
                .iter()
                .flat_map(|l| l.runs.iter())
                .any(|r| r.run_type == VisualRunType::CodeLens && r.text == "Run Test"),
            "expected VisualRunType::CodeLens run `Run Test`"
        );
        editor.clear_codelens(&mut measurer).unwrap();
        let cleared_lens = editor.build_render_model(&mut measurer).unwrap();
        assert!(
            !cleared_lens
                .lines
                .iter()
                .flat_map(|l| l.runs.iter())
                .any(|r| r.run_type == VisualRunType::CodeLens)
        );

        // 3. VS Code Snippet Tabstops via SweetEditor LinkedEditing
        editor.set_selection(1, 0, 1, 2, &mut measurer).unwrap();
        editor
            .insert_snippet("fn ${1:greet}(${2:who}: &str) { $0 }", &mut measurer)
            .unwrap();
        assert!(editor.is_in_linked_editing());
        assert_eq!(editor.selected_text(), "greet");
        assert!(
            editor
                .document()
                .unwrap()
                .text_utf8()
                .contains("fn greet(who: &str) {  }")
        );

        editor.linked_editing_next(&mut measurer).unwrap();
        assert!(editor.is_in_linked_editing());
        assert_eq!(editor.selected_text(), "who");

        editor.linked_editing_prev(&mut measurer).unwrap();
        assert!(editor.is_in_linked_editing());
        assert_eq!(editor.selected_text(), "greet");

        editor.cancel_linked_editing(&mut measurer).unwrap();
        assert!(!editor.is_in_linked_editing());

        // 4. Color Swatch InlayHint + visible_line_range()
        let swatch_argb = 0xFFFF5500_u32 as i32;
        editor
            .set_batch_line_inlay_hints(&[(0, vec![InlayHint::color(7, swatch_argb)])], &mut measurer)
            .unwrap();
        let color_model = editor.build_render_model(&mut measurer).unwrap();
        assert!(
            color_model
                .lines
                .iter()
                .flat_map(|l| l.runs.iter())
                .any(|r| r.run_type == VisualRunType::InlayHint && r.color_value == swatch_argb),
            "expected color swatch InlayHint with color_value == 0xFFFF5500"
        );
        let vis = editor
            .visible_line_range()
            .expect("visible_line_range should return Some after build_render_model");
        assert_eq!(vis.0, 0);
        assert!(vis.1 >= 1);
    }

    #[test]
    fn desktop_mouse_selection_ignores_touch_handles_and_supports_shift_click() {
        let mut measurer = FixedMonospaceMeasurer::default();
        let mut editor = Editor::new(&EditorOptions::default(), &mut measurer);
        let src = "... FirstArea ...\n............ SecondArea ...\n";
        editor
            .set_document(Document::from_utf8(src), &mut measurer)
            .unwrap();
        editor.set_viewport(800, 400, &mut measurer).unwrap();

        // 1. Select `FirstArea` on line 0 and populate handle cache with default (mobile) HandleConfig.
        editor.set_selection(0, 4, 0, 13, &mut measurer).unwrap();
        assert_eq!(editor.selected_text(), "FirstArea");
        let model = editor.build_render_model(&mut measurer).unwrap();
        let end_handle = model.selection_end_handle;
        assert!(end_handle.visible);

        // Locate `SecondArea` on line 1 (cols 13..23) and prove its start lies inside the default
        // mobile `end_hit_area` (`dx in [-8, 32.1], dy in [-8, 32.1]` from end_handle bottom).
        let (sx, sy, sh) = editor.position_rect(1, 13);
        let (ex, ey, eh) = editor.position_rect(1, 23);
        let start_pt = PointF {
            x: sx + 1.0,
            y: sy + sh * 0.5,
        };
        let end_pt = PointF {
            x: ex + 1.0,
            y: ey + eh * 0.5,
        };
        let dx = start_pt.x - end_handle.position.x;
        let dy = start_pt.y - (end_handle.position.y + end_handle.height);
        assert!(
            (-8.0..=32.1).contains(&dx) && (-8.0..=32.1).contains(&dy),
            "test setup must place SecondArea start inside default end_hit_area: dx={dx}, dy={dy}"
        );

        // 2. Desktop mouse drag over `SecondArea` MUST start a fresh selection instead of hijacking `FirstArea`.
        editor
            .handle_gesture_event(
                &GestureEvent::mouse(GestureEventType::MouseDown, start_pt.x, start_pt.y, MODIFIER_NONE),
                &mut measurer,
            )
            .unwrap();
        editor
            .handle_gesture_event(
                &GestureEvent::mouse(GestureEventType::MouseMove, end_pt.x, end_pt.y, MODIFIER_NONE),
                &mut measurer,
            )
            .unwrap();
        editor
            .handle_gesture_event(
                &GestureEvent::mouse(GestureEventType::MouseUp, end_pt.x, end_pt.y, MODIFIER_NONE),
                &mut measurer,
            )
            .unwrap();
        assert_eq!(editor.selected_text(), "SecondArea");
        assert_eq!(
            editor.selection_range(),
            Some(TextRange {
                start: TextPosition { line: 1, column: 13 },
                end: TextPosition { line: 1, column: 23 },
            })
        );

        // 3. Single mouse click inside the old end_hit_area MUST clear the previous selection & move caret.
        editor.set_selection(0, 4, 0, 13, &mut measurer).unwrap();
        let _ = editor.build_render_model(&mut measurer).unwrap();
        editor
            .handle_gesture_event(
                &GestureEvent::mouse(GestureEventType::MouseDown, start_pt.x, start_pt.y, MODIFIER_NONE),
                &mut measurer,
            )
            .unwrap();
        editor
            .handle_gesture_event(
                &GestureEvent::mouse(GestureEventType::MouseUp, start_pt.x, start_pt.y, MODIFIER_NONE),
                &mut measurer,
            )
            .unwrap();
        assert!(editor.selection_range().is_none());
        assert_eq!(editor.cursor_position(), TextPosition { line: 1, column: 13 });

        // 4. Touch input still drags the selection handle when HandleConfig is enabled,
        //    and stops matching once HandleConfig::disabled() is applied.
        editor.set_selection(0, 4, 0, 13, &mut measurer).unwrap();
        let model = editor.build_render_model(&mut measurer).unwrap();
        let anchor_x = model.selection_end_handle.position.x;
        let anchor_y = model.selection_end_handle.position.y + model.selection_end_handle.height;
        let touch_down = editor
            .handle_gesture_event(
                &GestureEvent::touch(GestureEventType::TouchDown, anchor_x, anchor_y),
                &mut measurer,
            )
            .unwrap();
        assert!(
            touch_down.handled && editor.selection_range().is_some(),
            "touch down on active handle should capture handle drag"
        );
        editor
            .handle_gesture_event(
                &GestureEvent::touch(GestureEventType::TouchUp, anchor_x, anchor_y),
                &mut measurer,
            )
            .unwrap();

        editor.set_handle_config(&HandleConfig::disabled()).unwrap();
        editor.set_selection(0, 4, 0, 13, &mut measurer).unwrap();
        let _ = editor.build_render_model(&mut measurer).unwrap();
        editor
            .handle_gesture_event(
                &GestureEvent::touch(GestureEventType::TouchDown, anchor_x, anchor_y),
                &mut measurer,
            )
            .unwrap();
        editor
            .handle_gesture_event(
                &GestureEvent::touch(GestureEventType::TouchUp, anchor_x, anchor_y),
                &mut measurer,
            )
            .unwrap();
        assert!(
            editor.selection_range().is_none(),
            "HandleConfig::disabled() must reject zero-area touch hits even at exact anchor (0, 0)"
        );

        // 5. Shift + Click extends selection directly from the caret even when no selection existed yet.
        editor.goto_position(0, 4, &mut measurer).unwrap();
        assert!(editor.selection_range().is_none());
        let (f_end_x, f_end_y, f_end_h) = editor.position_rect(0, 13);
        editor
            .handle_gesture_event(
                &GestureEvent::mouse(
                    GestureEventType::MouseDown,
                    f_end_x + 1.0,
                    f_end_y + f_end_h * 0.5,
                    MODIFIER_SHIFT,
                ),
                &mut measurer,
            )
            .unwrap();
        editor
            .handle_gesture_event(
                &GestureEvent::mouse(
                    GestureEventType::MouseUp,
                    f_end_x + 1.0,
                    f_end_y + f_end_h * 0.5,
                    MODIFIER_SHIFT,
                ),
                &mut measurer,
            )
            .unwrap();
        assert_eq!(editor.selected_text(), "FirstArea");

        // Second Shift + Click extends the existing selection from the original anchor to line 1.
        editor
            .handle_gesture_event(
                &GestureEvent::mouse(
                    GestureEventType::MouseDown,
                    end_pt.x,
                    end_pt.y,
                    MODIFIER_SHIFT,
                ),
                &mut measurer,
            )
            .unwrap();
        editor
            .handle_gesture_event(
                &GestureEvent::mouse(
                    GestureEventType::MouseUp,
                    end_pt.x,
                    end_pt.y,
                    MODIFIER_SHIFT,
                ),
                &mut measurer,
            )
            .unwrap();
        assert_eq!(
            editor.selection_range(),
            Some(TextRange {
                start: TextPosition { line: 0, column: 4 },
                end: TextPosition { line: 1, column: 23 },
            })
        );
    }
}
