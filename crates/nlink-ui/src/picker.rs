//! 파일을 고르는 창 — 본체는 형제 nexa-ui의 `nexa-dlg` [`FilePicker`](스스로 그리는 선택기 · OS의 대화상자를
//! 부르지 않는다). 이 파일은 화면의 글을 선택기의 라벨로 옮기고, 설정 파일(JSON)을 고르는 선택기를 만들 뿐이다
//! (형제 nexa-clip `crates/nclip-ui/src/picker_win.rs`와 같은 짜임). 선택기는 설정 창이 그 자리에 대신 그린다.

use nexa_dlg::{FileFilter, FileOps, FilePicker, PickerLabels, PickerMode};

use crate::i18n::{t, Msg};

/// 내보낼 때 내놓는 파일 이름.
pub(crate) const DEFAULT_NAME: &str = "nexa-link-ui-settings.json";

/// 같은 이름의 파일을 덮어쓰려면 이 시간 안에 한 번 더 눌러야 한다(형제 nexa-sql · nexa-clip과 같은 값).
const OVERWRITE_CONFIRM_MS: u64 = 5000;

fn labels() -> PickerLabels {
    labels_with(t)
}

/// 글을 내놓는 함수로 라벨을 채운다(시험은 프로세스의 언어를 바꾸지 않고 언어마다 채워 본다).
fn labels_with(t: impl Fn(Msg) -> &'static str) -> PickerLabels {
    PickerLabels {
        file_name: t(Msg::PkFileName).into(),
        file_type: t(Msg::PkFileType).into(),
        ok_open: t(Msg::PkOkOpen).into(),
        ok_save: t(Msg::PkOkSave).into(),
        ok_folder: t(Msg::PkOkFolder).into(),
        folder_name: t(Msg::PkFolderName).into(),
        cancel: t(Msg::PkCancel).into(),
        new_folder: t(Msg::PkNewFolder).into(),
        new_folder_name: t(Msg::PkNewFolderName).into(),
        show_hidden: t(Msg::PkShowHidden).into(),
        show_dot: t(Msg::PkShowDot).into(),
        col_name: t(Msg::PkColName).into(),
        col_modified: t(Msg::PkColModified).into(),
        col_size: t(Msg::PkColSize).into(),
        col_kind: t(Msg::PkColKind).into(),
        kind_folder: t(Msg::PkKindFolder).into(),
        kind_file: t(Msg::PkKindFile).into(),
        place_home: t(Msg::PkPlaceHome).into(),
        place_desktop: t(Msg::PkPlaceDesktop).into(),
        place_documents: t(Msg::PkPlaceDocuments).into(),
        place_downloads: t(Msg::PkPlaceDownloads).into(),
        place_drives: t(Msg::PkPlaceDrives).into(),
        kind_drive: t(Msg::PkKindDrive).into(),
        place_recent: t(Msg::PkPlaceRecent).into(),
        path_hint: t(Msg::PkPathHint).into(),
        err_not_found: t(Msg::PkErrNotFound).into(),
        err_exists: t(Msg::PkErrExists).into(),
        overwrite_ask: t(Msg::PkOverwriteAsk).into(),
        overwrite_yes: t(Msg::PkOverwriteYes).into(),
        err_bad_name: t(Msg::PkErrBadName).into(),
        err_list: t(Msg::PkErrList).into(),
        err_mkdir: t(Msg::PkErrMkdir).into(),
        menu_open: t(Msg::PkMenuOpen).into(),
        menu_copy_path: t(Msg::PkMenuCopyPath).into(),
        menu_copy_name: t(Msg::PkMenuCopyName).into(),
        menu_refresh: t(Msg::PkMenuRefresh).into(),
        menu_rename: t(Msg::PkMenuRename).into(),
        err_rename: t(Msg::PkErrRename).into(),
        menu_delete: t(Msg::PkMenuDelete).into(),
        err_delete: t(Msg::PkErrDelete).into(),
        perm_delete_ask: t(Msg::PkPermDeleteAsk).into(),
        menu_undo: t(Msg::PkMenuUndo).into(),
        menu_redo: t(Msg::PkMenuRedo).into(),
        err_undo: t(Msg::PkErrUndo).into(),
        multi_selected: t(Msg::PkMultiSelected).into(),
    }
}

/// 설정 파일을 고르는 선택기 — `save`면 저장할 자리(기본 이름을 내놓는다), 아니면 열 파일.
/// `start`가 없으면 홈 폴더에서 시작한다.
pub(crate) fn settings_file(save: bool, start: Option<&std::path::Path>) -> FilePicker {
    let filters = vec![
        FileFilter::new(t(Msg::PkFilterJson), &["json"]),
        FileFilter::new(t(Msg::PkFilterAll), &[]),
    ];
    let mode = if save {
        PickerMode::Save
    } else {
        PickerMode::Open
    };
    let mut picker = FilePicker::new(mode, start, filters, labels());
    picker.set_overwrite_confirm_ms(OVERWRITE_CONFIRM_MS);
    // 설정 파일 하나를 고르는 자리다 — 남의 파일의 이름을 바꾸거나 지우는 일은 여기서 하지 않는다.
    // 새 폴더는 내보낼 자리를 만드는 데 쓰이니 저장할 때만 둔다.
    picker.set_file_ops(FileOps {
        new_folder: save,
        ..FileOps::NONE
    });
    if save {
        picker.set_default_name(DEFAULT_NAME);
    }
    picker
}

/// Esc — 열린 것(목록 · 경로 입력 · 메뉴)이 있으면 선택기가 그것을 물린다. 없으면 `true`: 선택기를 닫을 차례다
/// (선택기는 Esc로 스스로 취소하지 않는다 — 형제 nexa-sql `file_win.rs`와 같은 가드).
pub(crate) fn escape(picker: &mut FilePicker) -> bool {
    use nexa_ctl::widget::Widget as _;
    if !picker.popup_open() {
        return true;
    }
    let mut inv = nexa_ctl::widget::Invalidations::default();
    picker.on_event(
        &nexa_ctl::event::InputEvent::Key {
            key: nexa_ctl::event::Key::Escape,
            shift: false,
            primary: false,
        },
        &mut inv,
    );
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use nexa_dlg::PickerAction;

    #[test]
    fn every_label_is_filled_in_both_languages_and_keeps_the_slots_the_picker_fills() {
        for lang in [Lang::En, Lang::Ko] {
            let l = labels_with(|msg| crate::i18n::tr(lang, msg));
            let all = [
                &l.file_name,
                &l.file_type,
                &l.ok_open,
                &l.ok_save,
                &l.ok_folder,
                &l.folder_name,
                &l.cancel,
                &l.new_folder,
                &l.new_folder_name,
                &l.show_hidden,
                &l.show_dot,
                &l.col_name,
                &l.col_modified,
                &l.col_size,
                &l.col_kind,
                &l.kind_folder,
                &l.kind_file,
                &l.place_home,
                &l.place_desktop,
                &l.place_documents,
                &l.place_downloads,
                &l.place_drives,
                &l.kind_drive,
                &l.place_recent,
                &l.path_hint,
                &l.err_not_found,
                &l.err_exists,
                &l.overwrite_ask,
                &l.overwrite_yes,
                &l.err_bad_name,
                &l.err_list,
                &l.err_mkdir,
                &l.menu_open,
                &l.menu_copy_path,
                &l.menu_copy_name,
                &l.menu_refresh,
                &l.menu_rename,
                &l.err_rename,
                &l.menu_delete,
                &l.err_delete,
                &l.perm_delete_ask,
                &l.menu_undo,
                &l.menu_redo,
                &l.err_undo,
                &l.multi_selected,
            ];
            assert!(all.iter().all(|v| !v.is_empty()), "{lang:?}");
            assert!(l.overwrite_ask.contains("{0}"), "{lang:?}");
            assert!(l.perm_delete_ask.contains("{0}"), "{lang:?}");
            assert!(
                l.multi_selected.contains("{0}") && l.multi_selected.contains("{1}"),
                "{lang:?}"
            );
        }
    }

    /// 시험이 보는 폴더 — 사용자의 홈이 아니라 이 시험만의 임시 폴더(끝나면 지운다).
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nlink-ui-picker-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        dir
    }

    /// 폴더를 다 읽을 때까지 시각을 준다.
    fn settle(picker: &mut FilePicker) {
        for at in 0..40_u64 {
            picker.tick(at * 16);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn the_picker_starts_where_it_is_told_draws_and_escape_cancels_it() {
        use nexa_ctl::controls::RecordCtx;
        use nexa_ctl::geom::Rect;
        use nexa_ctl::theme::Theme;
        use nexa_ctl::widget::{Invalidations, Widget};
        let dir = scratch("draw");
        std::fs::write(dir.join("kept.json"), "{}").expect("file");
        for save in [true, false] {
            let mut picker = settings_file(save, Some(&dir));
            assert_eq!(picker.current_dir(), dir.as_path());
            assert_eq!(picker.take_action(), PickerAction::None);
            let mut inv = Invalidations::default();
            picker.set_bounds(Rect::new(0, 0, 820, 600), &mut inv);
            settle(&mut picker);
            let mut dc = RecordCtx::with_surface(820, 600);
            picker.paint(&mut dc, &Theme::light());
            let says = |what: &str| dc.texts.iter().any(|(_, _, _, s)| s.contains(what));
            assert!(says("Cancel") && says(if save { "Save" } else { "Open" }));
            assert!(says("kept.json"), "the folder is listed");
            // 열린 것이 없으면 Esc는 닫으라는 뜻이다 — 선택기는 답을 내지 않는다.
            assert!(escape(&mut picker));
            assert_eq!(picker.take_action(), PickerAction::None);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 선택기는 고르기만 한다: Delete · Shift+Delete · 우클릭 메뉴 어느 길로도 파일의 이름을 바꾸거나 지우지 못한다.
    /// 새 폴더는 저장할 때만 있다.
    #[test]
    fn the_picker_cannot_rename_or_delete_and_makes_folders_only_when_saving() {
        use nexa_ctl::controls::RecordCtx;
        use nexa_ctl::event::{InputEvent, Key};
        use nexa_ctl::geom::Rect;
        use nexa_ctl::theme::Theme;
        use nexa_ctl::widget::{Invalidations, Widget};
        let dir = scratch("ops");
        let kept = dir.join("kept.json");
        std::fs::write(&kept, "{}").expect("file");
        for save in [true, false] {
            let mut picker = settings_file(save, Some(&dir));
            assert_eq!(
                picker.file_ops(),
                FileOps {
                    new_folder: save,
                    rename: false,
                    trash: false,
                    delete: false
                }
            );
            let mut inv = Invalidations::default();
            picker.set_bounds(Rect::new(0, 0, 820, 600), &mut inv);
            settle(&mut picker);
            let draw = |picker: &mut FilePicker| {
                let mut dc = RecordCtx::with_surface(820, 600);
                picker.paint(&mut dc, &Theme::light());
                dc
            };
            let dc = draw(&mut picker);
            let says = |dc: &RecordCtx, what: &str| dc.texts.iter().any(|(_, _, _, s)| s == what);
            assert_eq!(says(&dc, "New folder"), save, "the button");
            // 목록의 그 파일을 눌러 고르고(포커스가 목록에 간다) 지우는 키를 누른다.
            let (x, y) = dc
                .texts
                .iter()
                .find(|(_, _, _, s)| s == "kept.json")
                .map(|(x, y, _, _)| (*x + 4, *y + 4))
                .expect("listed");
            picker.on_event(
                &InputEvent::MouseDown {
                    x,
                    y,
                    shift: false,
                    primary: false,
                },
                &mut inv,
            );
            picker.on_event(&InputEvent::MouseUp { x, y }, &mut inv);
            for shift in [false, true, true] {
                picker.on_event(
                    &InputEvent::Key {
                        key: Key::Delete,
                        shift,
                        primary: false,
                    },
                    &mut inv,
                );
            }
            settle(&mut picker);
            assert!(kept.is_file(), "still there");
            // 우클릭 메뉴에 이름 바꾸기 · 삭제가 없다(열기는 있다 — 메뉴가 뜬 것이다).
            picker.on_event(&InputEvent::RightDown { x, y }, &mut inv);
            assert!(picker.popup_open(), "the menu is up");
            let dc = draw(&mut picker);
            assert!(says(&dc, "Open") && !says(&dc, "Rename") && !says(&dc, "Delete"));
        }
        assert_eq!(std::fs::read_dir(&dir).expect("dir").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 창 없이 실제 글꼴로 그려 파일로 남긴다(`NLINK_UI_SHOT=<폴더>` — 설정 화면의 그림과 같은 방식).
    #[test]
    fn shot_the_picker_drawn_without_a_window() {
        use nexa_ctl::controls::Control as _;
        use nexa_ctl::geom::Rect;
        use nexa_ctl::theme::Theme;
        use nexa_ctl::widget::{Invalidations, Widget};
        let Some(out_dir) = std::env::var_os("NLINK_UI_SHOT") else {
            return;
        };
        let dir = scratch("shot");
        std::fs::write(dir.join("nexa-link-ui-settings.json"), "{}").expect("file");
        let found = nexa_font::system_ui_font().expect("a system font");
        let font = nexa_gfx::Font::from_static(found.data, found.index).expect("font");
        let (w, h, scale) = (1640_usize, 1200_usize, 2.0_f32);
        let mut picker = settings_file(true, Some(&dir));
        let mut inv = Invalidations::default();
        picker.set_scale(scale);
        picker.set_bounds(Rect::new(0, 0, w as i32, h as i32), &mut inv);
        settle(&mut picker);
        let mut buf = vec![0_u32; w * h];
        {
            let mut gfx = nexa_gfx::Surface::new(&mut buf, w, h);
            let mut dc = nexa_ctl::raster::RasterCtx::new(&mut gfx, &font, scale);
            nexa_ctl::draw::DrawCtx::fill_rect(
                &mut dc,
                Rect::new(0, 0, w as i32, h as i32),
                Theme::light().window_bg,
            );
            picker.paint(&mut dc, &Theme::light());
        }
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        for px in &buf {
            out.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, *px as u8]);
        }
        std::fs::write(std::path::Path::new(&out_dir).join("picker.ppm"), out).expect("write");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
