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
    }
}
