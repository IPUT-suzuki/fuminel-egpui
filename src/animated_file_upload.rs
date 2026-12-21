//! EasyUI's Animated File Upload (<https://easyui.site/components/animated-file-upload>): a drop zone that lifts as
//! files are dragged over it, opens the file picker when clicked, and lists the files with their upload's progress,
//! errors to retry, and completed ones to clear.
//!
//! It is a view, as it takes the focus and runs the uploads:
//!
//! ```no_run
//! use egpui::AnimatedFileUpload;
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Page {
//!     upload: Entity<AnimatedFileUpload>,
//! }
//!
//! impl Page {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let upload = cx.new(|cx| {
//!             AnimatedFileUpload::new(window, cx)
//!                 .accept("image/*,application/pdf")
//!                 .max_size(15 * 1024 * 1024)
//!                 .on_upload_complete(|file, _, _| println!("Uploaded: {}", file.name))
//!         });
//!         Self { upload }
//!     }
//! }
//! # impl Render for Page {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.upload.clone() }
//! # }
//! ```
//!
//! # EasyUI との違い
//!
//! - The `<input type="file">` is the system's file picker ([`App::prompt_for_paths`]). It cannot be told what
//!   `accept` takes, so the files it gives that `accept` does not take are left out afterwards; dropped files are not
//!   checked, as in a browser. A file is its path ([`UploadFileItem::path`] for `rawFile`): its size is read from the
//!   disk, and its type (`File.type`) is told from its extension, as browsers do (`.ts` is `video/mp2t`).
//! - `onFilesSelected` gets the paths, and `uploadHandler` returns a [`Task`] whose error is the message
//!   (`err.message`; an empty one shows `'Upload failed'`) and reports its progress through an [`UploadProgress`].
//! - The drop zone's `scale` (1.01 while files are over it) scales its ground and border, its icon's box and its text
//!   (their sizes), and the icon's box's (1.08) its ground, border and icon, about their centers: GPUI cannot scale an
//!   element. A file's `scale` as it comes in (0.98) and goes (0.95) is left out: it fades and moves only.
//! - The progress bar is painted on a `canvas`, cut to the row's inner rounded corners: GPUI's `overflow_hidden`
//!   cuts to a rectangle, where the row's `overflow-hidden` and `rounded-xl` cut the bar to the corners' shape.
//! - The files move to their new places as framer-motion's `layout` moves them (with `springGentle`): by their
//!   position only.
//! - A size of 1 TB or more is shown in GB (EasyUI shows `undefined` for its unit).
//! - `className` is left out.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use web_time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{
    Animation, AnimationExt, App, ClickEvent, Context, Div, ElementId, ExternalPaths, FocusHandle, FontWeight,
    HighlightStyle, Hsla, IntoElement, KeyDownEvent, ParentElement, PathPromptOptions, Render, SharedString, Stateful,
    Styled, StyledText, Task, WeakEntity, Window, canvas, div, prelude::*, px, rgb,
};

use crate::canvas_2d;
use crate::focus::{self, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout::Measured;
use crate::layout_motion::layout_motion;
use crate::motion::{self, Easing, Spring, Tween};
use crate::overlay::child_id;
use crate::pointer::Pointer;
use crate::pressable::{self};
use crate::tailwind::TailwindText;
use crate::tailwind::{BREAKPOINT_SM, EMERALD_400, EMERALD_500, ROSE_400, ROSE_500, WHITE};
use crate::text::TrackedText;
use crate::theme::ActiveTheme;
use crate::truncate::TruncatedText;

/// Tailwind's `tracking-wider`, in em: the file list's header.
const TRACKING_WIDER: f32 = 0.05;

/// Where a file's upload is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FileUploadStatus {
    /// `'queued'`: shown as uploading, without the bar.
    Queued,
    /// `'uploading'`
    Uploading,
    /// `'processing'`: past 90%.
    Processing,
    /// `'complete'`
    Complete,
    /// `'error'`
    Error,
}

/// A file of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct UploadFileItem {
    /// What tells it apart from the other files.
    pub id: SharedString,
    /// The file's name.
    pub name: SharedString,
    /// The size in bytes.
    pub size: u64,
    /// The MIME type (`File.type`): empty when unknown.
    pub file_type: SharedString,
    /// The upload's progress, from 0 to 100.
    pub progress: f64,
    /// Where the upload is.
    pub status: FileUploadStatus,
    /// Why it failed.
    pub error_message: Option<SharedString>,
    /// The file on the disk (`rawFile`).
    pub path: Option<PathBuf>,
}

impl UploadFileItem {
    /// A file at `progress` 0, uploading.
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>, size: u64) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            size,
            file_type: SharedString::default(),
            progress: 0.,
            status: FileUploadStatus::Uploading,
            error_message: None,
            path: None,
        }
    }

    /// The MIME type.
    pub fn file_type(mut self, file_type: impl Into<SharedString>) -> Self {
        self.file_type = file_type.into();
        self
    }

    /// The upload's progress, from 0 to 100.
    pub fn progress(mut self, progress: f64) -> Self {
        self.progress = progress;
        self
    }

    /// Where the upload is.
    pub fn status(mut self, status: FileUploadStatus) -> Self {
        self.status = status;
        self
    }

    /// Why it failed.
    pub fn error_message(mut self, message: impl Into<SharedString>) -> Self {
        self.error_message = Some(message.into());
        self
    }

    /// The file on the disk.
    pub fn path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }
}

/// The drop zone's size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FileUploadVariant {
    /// `'standard'`: at least 180px high.
    #[default]
    Standard,
    /// `'compact'`: at least 120px high.
    Compact,
}

/// What an [`AnimatedFileUpload::upload_handler`] reports its progress through.
#[derive(Clone)]
pub struct UploadProgress {
    view: WeakEntity<AnimatedFileUpload>,
    id: SharedString,
}

impl UploadProgress {
    /// Shows the file's upload at `progress` (0 to 100).
    pub fn report(&self, progress: f64, cx: &mut App) {
        let id = self.id.clone();
        self.view
            .update(cx, |this, cx| {
                if let Some(file) = this.files.iter_mut().find(|file| file.id == id) {
                    file.progress = progress;
                    cx.notify();
                }
            })
            .ok();
    }
}

type FilesHandler = Rc<dyn Fn(&[PathBuf], &mut Window, &mut App) + 'static>;
type FileHandler = Rc<dyn Fn(&UploadFileItem, &mut Window, &mut App) + 'static>;
type UploadHandler =
    Rc<dyn Fn(&UploadFileItem, UploadProgress, &mut Window, &mut App) -> Task<Result<(), SharedString>> + 'static>;

/// `formatFileSize`: `0 B`, or the size in the largest unit it fills, to one decimal without a trailing `.0`.
fn format_file_size(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".into();
    }
    const SIZES: [&str; 4] = ["B", "KB", "MB", "GB"];
    let bytes = bytes as f64;
    let unit = ((bytes.ln() / 1024f64.ln()).floor() as usize).min(SIZES.len() - 1);
    let value = bytes / 1024f64.powi(unit as i32);
    // `toFixed(1)` rounds a tie up, where Rust's formatting rounds it to even.
    let tenths = (value * 10. + 0.5).floor() as u64;
    let number = if tenths.is_multiple_of(10) {
        format!("{}", tenths / 10)
    } else {
        format!("{}.{}", tenths / 10, tenths % 10)
    };
    format!("{number} {}", SIZES[unit])
}

/// A number as JavaScript prints it in a template.
fn js_number(value: f64) -> String {
    if value == 0. { "0".into() } else { format!("{value}") }
}

fn extension(name: &str) -> String {
    name.rsplit('.').next().unwrap_or_default().to_lowercase()
}

/// The MIME type a browser gives a file of this name.
fn mime_type(name: &str) -> &'static str {
    match extension(name).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "ico" => "image/vnd.microsoft.icon",
        "tif" | "tiff" => "image/tiff",
        "heic" => "image/heic",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "ts" => "video/mp2t",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "m4a" => "audio/x-m4a",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "zip" => "application/zip",
        "gz" => "application/gzip",
        "tar" => "application/x-tar",
        "7z" => "application/x-7z-compressed",
        "rar" => "application/vnd.rar",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "txt" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "xml" => "text/xml",
        _ => "",
    }
}

/// Whether `accept` (types and extensions with commas between) takes a file of this name and type, as a file
/// picker does. No `accept` takes every file.
fn accepts(accept: Option<&str>, name: &str, mime: &str) -> bool {
    let Some(accept) = accept.filter(|accept| !accept.trim().is_empty()) else {
        return true;
    };
    let (name, mime) = (name.to_lowercase(), mime.to_lowercase());
    accept.split(',').map(|token| token.trim().to_lowercase()).any(|token| {
        if token.starts_with('.') {
            name.ends_with(&token)
        } else if let Some(group) = token.strip_suffix("/*") {
            mime.split('/').next() == Some(group) && mime.contains('/')
        } else {
            !token.is_empty() && mime == token
        }
    })
}

/// `getFileIcon`.
fn file_icon(name: &str, mime: &str) -> IconName {
    let ext = extension(name);
    let ext = ext.as_str();
    if mime.starts_with("image/") || ["jpg", "jpeg", "png", "svg", "webp", "gif"].contains(&ext) {
        IconName::Image
    } else if mime.starts_with("video/") || ["mp4", "mov", "webm", "mkv"].contains(&ext) {
        IconName::Film
    } else if mime.starts_with("audio/") || ["mp3", "wav", "ogg", "flac"].contains(&ext) {
        IconName::Music
    } else if ["zip", "rar", "tar", "gz", "7z"].contains(&ext) {
        IconName::Archive
    } else if ["ts", "tsx", "js", "jsx", "json", "html", "css", "py", "rs", "go"].contains(&ext) {
        IconName::Code
    } else if ["pdf", "doc", "docx", "txt", "md"].contains(&ext) {
        IconName::FileText
    } else {
        IconName::File
    }
}

/// `animate-pulse`: to half opacity and back every 2 seconds.
fn pulse(id: ElementId, element: Div) -> impl IntoElement {
    element.with_animation(id, Animation::new(Duration::from_secs(2)).repeat(), |element, t| {
        element.opacity(motion::keyframes(
            &[1., 0.5, 1.],
            t,
            Easing::CubicBezier(0.4, 0., 0.6, 1.),
        ))
    })
}

/// A drop zone and the list of its files. See the [module](self).
pub struct AnimatedFileUpload {
    multiple: bool,
    accept: Option<SharedString>,
    max_size: u64,
    max_files: usize,
    drop_title: SharedString,
    drop_subtitle: SharedString,
    variant: FileUploadVariant,
    disabled: bool,
    on_files_selected: Option<FilesHandler>,
    on_upload_complete: Option<FileHandler>,
    upload_handler: Option<UploadHandler>,
    files: Vec<UploadFileItem>,
    is_drag_over: bool,
    focus_handle: FocusHandle,
    /// The files as last drawn, which the list shows as it goes (`AnimatePresence`).
    shown_files: Vec<UploadFileItem>,
    /// Whether the last frame showed files.
    was_shown: bool,
    /// Counts the times the list went, for the fading of its files.
    exits: u64,
    /// Counts the changes of the files' order, for their layout animation.
    layout_generation: u64,
}

impl AnimatedFileUpload {
    /// A drop zone with EasyUI's texts and no files.
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        Self {
            multiple: true,
            accept: None,
            max_size: 25 * 1024 * 1024,
            max_files: 10,
            drop_title: "Drop files here".into(),
            drop_subtitle: "or browse from your device".into(),
            variant: FileUploadVariant::Standard,
            disabled: false,
            on_files_selected: None,
            on_upload_complete: None,
            upload_handler: None,
            files: Vec::new(),
            is_drag_over: false,
            focus_handle,
            shown_files: Vec::new(),
            was_shown: false,
            exits: 0,
            layout_generation: 0,
        }
    }

    /// Whether more than one file may be chosen and dropped (`true`); with `false`, a new file replaces the list.
    pub fn multiple(mut self, multiple: bool) -> Self {
        self.multiple = multiple;
        self
    }

    /// The types and extensions the file picker takes, with commas between (`"image/*,application/pdf"`,
    /// `".png,.jpg"`); EasyUI's list of them is the same joined with commas.
    pub fn accept(mut self, accept: impl Into<SharedString>) -> Self {
        self.accept = Some(accept.into());
        self
    }

    /// The largest size a file may have, in bytes (25 MB); a larger one shows an error. 0 checks no size (and, as
    /// in EasyUI, shows a `0` after the subtitle).
    pub fn max_size(mut self, bytes: u64) -> Self {
        self.max_size = bytes;
        self
    }

    /// How many files the list keeps (10).
    pub fn max_files(mut self, max: usize) -> Self {
        self.max_files = max;
        self
    }

    /// The drop zone's title (`'Drop files here'`).
    pub fn drop_title(mut self, title: impl Into<SharedString>) -> Self {
        self.drop_title = title.into();
        self
    }

    /// The line below the title (`'or browse from your device'`).
    pub fn drop_subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.drop_subtitle = subtitle.into();
        self
    }

    /// The drop zone's size ([`FileUploadVariant::Standard`]).
    pub fn variant(mut self, variant: FileUploadVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Whether it takes no files: faded, with a solid border.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The files listed at first. Their uploads do not run.
    pub fn initial_files(mut self, files: impl IntoIterator<Item = UploadFileItem>) -> Self {
        self.files = files.into_iter().collect();
        self
    }

    /// The files listed now.
    pub fn files(&self) -> &[UploadFileItem] {
        &self.files
    }

    /// Runs `handler` with the files dropped or chosen (only the first without [`AnimatedFileUpload::multiple`]).
    pub fn on_files_selected(mut self, handler: impl Fn(&[PathBuf], &mut Window, &mut App) + 'static) -> Self {
        self.on_files_selected = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with a file when its upload completes.
    ///
    /// As in EasyUI, a file that [`AnimatedFileUpload::upload_handler`] uploaded is given as it was when its upload
    /// started, and a retried one that it uploaded runs no handler.
    pub fn on_upload_complete(mut self, handler: impl Fn(&UploadFileItem, &mut Window, &mut App) + 'static) -> Self {
        self.on_upload_complete = Some(Rc::new(handler));
        self
    }

    /// Uploads each file with `handler`, in place of the simulated upload that takes about a second: the task's
    /// error is shown as the file's error, and the file reports its progress through the [`UploadProgress`].
    pub fn upload_handler(
        mut self,
        handler: impl Fn(&UploadFileItem, UploadProgress, &mut Window, &mut App) -> Task<Result<(), SharedString>> + 'static,
    ) -> Self {
        self.upload_handler = Some(Rc::new(handler));
        self
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: self.multiple,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                let accept = this.accept.clone();
                let paths: Vec<PathBuf> = paths
                    .into_iter()
                    .filter(|path| {
                        let name = file_name(path);
                        accepts(accept.as_ref().map(|accept| accept.as_ref()), &name, mime_type(&name))
                    })
                    .collect();
                this.take_paths(paths, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// `handleDrop` and `handleFileInputChange`: the first file only without `multiple`.
    fn take_paths(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let paths = if self.multiple {
            paths
        } else {
            paths.into_iter().take(1).collect()
        };
        self.process_incoming_files(paths, window, cx);
    }

    /// `processIncomingFiles`.
    fn process_incoming_files(&mut self, incoming: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis());
        let items: Vec<UploadFileItem> = incoming
            .iter()
            .map(|path| {
                let name = file_name(path);
                let size = std::fs::metadata(path).map_or(0, |metadata| metadata.len());
                let item = UploadFileItem::new(
                    format!("{name}-{millis}-{}", canvas_2d::random_base36(5)),
                    name.clone(),
                    size,
                )
                .file_type(mime_type(&name))
                .path(path.clone());
                if self.max_size > 0 && size > self.max_size {
                    item.status(FileUploadStatus::Error).error_message(format!(
                        "File exceeds maximum allowed size ({})",
                        format_file_size(self.max_size)
                    ))
                } else {
                    item
                }
            })
            .collect();

        let mut files = items.clone();
        if self.multiple {
            files.append(&mut self.files);
        }
        files.truncate(self.max_files);
        self.files = files;
        cx.notify();

        if let Some(handler) = self.on_files_selected.clone() {
            handler(&incoming, window, cx);
        }
        for item in items {
            if item.status != FileUploadStatus::Error {
                self.upload(item, true, window, cx);
            }
        }
    }

    /// Starts `item`'s upload, with the handler or the simulation; `first` tells a first upload from a retry.
    fn upload(&mut self, item: UploadFileItem, first: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(handler) = self.upload_handler.clone() else {
            self.simulate_upload(item.id, window, cx);
            return;
        };
        let progress = UploadProgress {
            view: cx.entity().downgrade(),
            id: item.id.clone(),
        };
        let task = handler(&item, progress, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let complete = this.update(cx, |this, cx| {
                if let Some(file) = this.files.iter_mut().find(|file| file.id == item.id) {
                    match &result {
                        Ok(()) => {
                            file.progress = 100.;
                            file.status = FileUploadStatus::Complete;
                        }
                        Err(message) => {
                            file.status = FileUploadStatus::Error;
                            file.error_message = Some(if message.is_empty() {
                                "Upload failed".into()
                            } else {
                                message.clone()
                            });
                        }
                    }
                    cx.notify();
                }
                this.on_upload_complete.clone().filter(|_| first && result.is_ok())
            });
            if let Ok(Some(handler)) = complete {
                cx.update(|window, cx| handler(&item, window, cx)).ok();
            }
        })
        .detach();
    }

    /// `simulateUpload`: every 180ms, 12 to 29 points more; past 90, processing at 92; at 100, complete.
    fn simulate_upload(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let mut current = 0_f64;
            loop {
                cx.background_executor().timer(Duration::from_millis(180)).await;
                current += f64::from((canvas_2d::random() * 18.).floor().min(17.)) + 12.;
                let done = current >= 100.;
                let complete = this.update(cx, |this, cx| {
                    let file = this.files.iter_mut().find(|file| file.id == id)?;
                    if done {
                        file.progress = 100.;
                        file.status = FileUploadStatus::Complete;
                    } else if current >= 90. {
                        file.progress = 92.;
                        file.status = FileUploadStatus::Processing;
                    } else {
                        file.progress = current;
                        file.status = FileUploadStatus::Uploading;
                    }
                    cx.notify();
                    let file = file.clone();
                    done.then(|| this.on_upload_complete.clone().map(|handler| (handler, file)))
                        .flatten()
                });
                match complete {
                    Err(_) => break,
                    Ok(Some((handler, file))) => {
                        cx.update(|window, cx| handler(&file, window, cx)).ok();
                    }
                    Ok(None) => {}
                }
                if done {
                    break;
                }
            }
        })
        .detach();
    }

    fn retry(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.files.iter_mut().find(|file| &file.id == id) else {
            return;
        };
        // The upload gets the file as it was before the retry, as EasyUI's does.
        let item = file.clone();
        file.progress = 0.;
        file.status = FileUploadStatus::Uploading;
        file.error_message = None;
        cx.notify();
        self.upload(item, false, window, cx);
    }

    fn remove(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        self.files.retain(|file| &file.id != id);
        cx.notify();
    }

    fn clear_completed(&mut self, cx: &mut Context<Self>) {
        self.files.retain(|file| file.status != FileUploadStatus::Complete);
        cx.notify();
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn hsla(color: u32) -> Hsla {
    rgb(color).into()
}

/// How far the pointer over the element `id` has turned it to its hover look (`transition-colors`).
fn hover(window: &mut Window, cx: &mut App, id: &ElementId) -> (Pointer, f32) {
    let pointer = Pointer::of(window, cx, id);
    let target = if pointer.hovered { 1. } else { 0. };
    let amount = motion::animate(window, cx, child_id(id, "hover"), target, Tween::tailwind(0.15));
    (pointer, amount)
}

/// A button of a file's: `p-1 rounded-md text-text-subtle hover:bg-surface-raised transition-colors`, its icon turning
/// to `hover` over it.
/// A file's `<button>` in `p-1 rounded-md … focus-ring`.
fn file_button(window: &mut Window, cx: &mut App, id: ElementId, icon: IconName, hover_color: Hsla) -> Stateful<Div> {
    let theme = cx.theme().clone();
    let (pointer, hovered) = hover(window, cx, &id);
    let focus = keyed_focus(window, cx, child_id(&id, "focus"), true);
    let focus_shown = focus::is_focus_visible(&focus, window, cx);
    pointer
        .track(div().id(id))
        .track_focus(&focus)
        .relative()
        .flex()
        .p_1()
        .rounded(theme.rounded_md())
        .bg(motion::mix_css(
            theme.surface_raised.opacity(0.),
            theme.surface_raised,
            hovered,
        ))
        .cursor_pointer()
        .child(
            Icon::new(icon)
                .size(px(14.))
                .color(motion::mix_css(theme.text_subtle, hover_color, hovered)),
        )
        .when(focus_shown, |button| {
            button.child(focus::focus_ring(theme.rounded_md(), theme.accent_ring))
        })
}

impl AnimatedFileUpload {
    fn drop_zone(&mut self, window: &mut Window, cx: &mut Context<Self>, key: &ElementId) -> Stateful<Div> {
        let theme = cx.theme().clone();
        let sm = window.viewport_size().width >= BREAKPOINT_SM;
        let disabled = self.disabled;
        if !cx.has_active_drag() {
            // The files' drag left the window, which sends no move.
            self.is_drag_over = false;
        }
        let drag_over = self.is_drag_over;
        let id = child_id(key, "zone");
        let pointer = Pointer::of(window, cx, &id);
        let hovered = pointer.hovered && !disabled;

        let lift = motion::animate(
            window,
            cx,
            child_id(&id, "drag"),
            if drag_over { 1. } else { 0. },
            Spring::SNAPPY,
        );
        let edge = motion::animate(
            window,
            cx,
            child_id(&id, "edge"),
            if drag_over || hovered { 1. } else { 0. },
            Spring::SNAPPY,
        );
        let icon_white = motion::animate(
            window,
            cx,
            child_id(&id, "icon"),
            if drag_over { 1. } else { 0. },
            Tween::tailwind(0.15),
        );

        let radius = theme.rounded_xl();
        let scale = motion::lerp(1., 1.01, lift);
        let ground = pressable::scaled(scale)
            .rounded(radius * scale)
            .border_1()
            .border_color(motion::mix(rgb(0x1f1f1f), rgb(0x4a4a4a), edge))
            .bg(motion::mix(rgb(0x0e0e0e), rgb(0x141414), lift))
            .when(!disabled, |ground| ground.border_dashed());

        // `scale: 1.01` scales the whole zone about its centre: its centred content grows by `scale` in place.
        let box_scale = motion::lerp(1., 1.08, lift);
        let icon_box = div()
            .relative()
            .top(px(-3. * lift * scale))
            .size(px(40. * scale))
            .mb(px(12. * scale))
            .flex()
            .items_center()
            .justify_center()
            .child(
                pressable::scaled(box_scale)
                    .rounded(theme.rounded_lg() * box_scale * scale)
                    .bg(theme.surface_raised)
                    .border_1()
                    .border_color(theme.border),
            )
            .child(
                Icon::new(IconName::Upload)
                    .size(px(20. * scale))
                    .scale(box_scale)
                    .color(motion::mix_css(theme.text_subtle, hsla(WHITE), icon_white)),
            );

        let limit = if self.max_size > 0 {
            format!("(up to {})", format_file_size(self.max_size))
        } else {
            // `{maxSize && …}` renders the 0.
            "0".into()
        };
        let subtitle = format!("{} {limit}", self.drop_subtitle);
        let limit_range = (subtitle.len() - limit.len())..subtitle.len();
        let subtitle = StyledText::new(subtitle).with_highlights((self.max_size > 0).then(|| {
            (
                limit_range,
                HighlightStyle {
                    color: Some(theme.text_subtle),
                    ..Default::default()
                },
            )
        }));

        let (padding, min_height) = match (self.variant, sm) {
            (FileUploadVariant::Compact, false) => (20., 120.),
            (FileUploadVariant::Compact, true) => (24., 120.),
            (_, false) => (32., 180.),
            (_, true) => (40., 180.),
        };
        // `tabIndex={disabled ? -1 : 0}` and `focus-ring`: the ring shows when a key moved the focus here.
        let focused = !disabled && focus::is_focus_visible(&self.focus_handle, window, cx);

        pointer
            .track(div().id(id))
            .track_focus(&self.focus_handle.clone().tab_stop(!disabled))
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .text_center()
            .p(px(padding))
            .min_h(px(min_height))
            .map(|zone| {
                if disabled {
                    zone.opacity(0.4).cursor_not_allowed()
                } else {
                    zone.cursor_pointer()
                }
            })
            // `onKeyDown`: Enter and Space open the picker as they go down.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") && !this.disabled {
                    cx.stop_propagation();
                    this.browse(window, cx);
                }
            }))
            // A `div`: GPUI's click on the keys' release is not a browser's, which clicks no `div`.
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if !event.is_keyboard() {
                    this.browse(window, cx);
                }
            }))
            .on_drag_move::<ExternalPaths>(cx.listener(|this, event: &gpui::DragMoveEvent<ExternalPaths>, _, cx| {
                let over = !this.disabled && event.bounds.contains(&event.event.position);
                if over != this.is_drag_over {
                    this.is_drag_over = over;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.is_drag_over = false;
                cx.notify();
                if !this.disabled {
                    this.take_paths(paths.paths().to_vec(), window, cx);
                }
            }))
            .child(ground)
            .child(icon_box)
            // `w_full`: a text sized by its content is placed at the width taffy measured first, off the centre.
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(4. * scale))
                    .child(
                        div()
                            .text_size(px(14. * scale))
                            .line_height(px(20. * scale))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_primary)
                            .child(self.drop_title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12. * scale))
                            .line_height(px(16. * scale))
                            .text_color(theme.text_secondary)
                            .child(subtitle),
                    ),
            )
            .when(focused, |zone| zone.child(focus::focus_ring(radius, theme.accent_ring)))
    }

    fn file_row(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        file: &UploadFileItem,
        key: &ElementId,
        sm: bool,
    ) -> Div {
        let theme = cx.theme().clone();
        let is_error = file.status == FileUploadStatus::Error;
        let is_complete = file.status == FileUploadStatus::Complete;
        let is_processing = file.status == FileUploadStatus::Processing;
        let is_uploading = file.status == FileUploadStatus::Uploading;
        let error = motion::animate(
            window,
            cx,
            child_id(key, "error"),
            if is_error { 1. } else { 0. },
            Tween::tailwind(0.15),
        );
        let complete = motion::animate(
            window,
            cx,
            child_id(key, "complete"),
            if is_complete { 1. } else { 0. },
            Tween::tailwind(0.15),
        );
        let (rose, emerald) = (hsla(ROSE_500), hsla(EMERALD_500));
        let border = motion::mix_css(
            motion::mix_css(theme.border, rose.opacity(0.3), error),
            emerald.opacity(0.3),
            complete,
        );
        let ground = motion::mix_css(
            motion::mix_css(theme.surface, rose.opacity(0.05), error),
            emerald.opacity(0.05),
            complete,
        );

        let (icon_bg, icon_border, icon_color) = if is_error {
            (rose.opacity(0.1), rose.opacity(0.3), hsla(ROSE_400))
        } else if is_complete {
            (emerald.opacity(0.1), emerald.opacity(0.3), hsla(EMERALD_400))
        } else {
            (theme.surface_raised, theme.border, theme.text_secondary)
        };

        let status = if is_error {
            div()
                .flex()
                .items_center()
                .gap_1()
                .min_w_0()
                .text_color(rgb(ROSE_400))
                .child(Icon::new(IconName::CircleAlert).size(px(12.)).color(rgb(ROSE_400)))
                .child(div().min_w_0().truncate().child(TruncatedText::new(
                    file.error_message.clone().unwrap_or("Upload failed".into()),
                )))
                .into_any_element()
        } else if is_complete {
            div()
                .flex()
                .items_center()
                .gap_1()
                .text_color(rgb(EMERALD_400))
                .child(Icon::new(IconName::Check).size(px(12.)).color(rgb(EMERALD_400)))
                .child("Ready")
                .into_any_element()
        } else if is_processing {
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .font_family(theme.font_mono.clone())
                .text_size(px(10.))
                .line_height(px(15.))
                .text_color(theme.text_secondary)
                .child(pulse(
                    child_id(key, "pulse"),
                    div().size_1p5().rounded_full().bg(hsla(WHITE).opacity(0.7)),
                ))
                .child("Processing...")
                .into_any_element()
        } else {
            div()
                .font_family(theme.font_mono.clone())
                .text_size(px(10.))
                .line_height(px(15.))
                .text_color(theme.text_subtle)
                .child(format!("Uploading {}%", js_number(file.progress)))
                .into_any_element()
        };

        let id = file.id.clone();
        let retry = is_error.then(|| {
            file_button(window, cx, child_id(key, "retry"), IconName::RotateCcw, hsla(WHITE))
                .on_click(cx.listener(move |this, _, window, cx| this.retry(&id, window, cx)))
        });
        let id = file.id.clone();
        let remove = file_button(window, cx, child_id(key, "remove"), IconName::X, theme.text_primary)
            .on_click(cx.listener(move |this, _, _, cx| this.remove(&id, cx)));

        let bar = (is_uploading || is_processing).then(|| {
            let width = motion::animate_from(
                window,
                cx,
                child_id(key, "bar"),
                0.,
                (file.progress / 100.) as f32,
                Tween::new(0.15, Easing::EASE_OUT),
            );
            // The row's `overflow-hidden` cuts the bar at its padding box's rounded corners (the border's radius
            // less its width); GPUI's `overflow_hidden` cuts to a rectangle, so the bar is painted cut.
            let radius = f32::from(theme.rounded_xl()) - 1.;
            let (track, fill) = (theme.surface_raised, hsla(0xfafafa));
            let width = width.max(0.);
            div().absolute().bottom_0().left_0().right_0().h(px(2.)).child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                        let tall = 2. * radius + h;
                        let corners = canvas_2d::rounded_rect(x, y + h - tall, w, tall, [0., 0., radius, radius]);
                        let bar = |share: f32| canvas_2d::rounded_rect(x, y, w * share, h, [0.; 4]);
                        canvas_2d::fill_clipped(window, &bar(1.), &[&corners], track);
                        if width > 0. {
                            canvas_2d::fill_clipped(window, &bar(width), &[&corners], fill);
                        }
                    },
                )
                .size_full(),
            )
        });

        div()
            .relative()
            .overflow_hidden()
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(border)
            .bg(ground)
            .p(px(if sm { 14. } else { 12. }))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .size_8()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(theme.rounded_lg())
                            .border_1()
                            .border_color(icon_border)
                            .bg(icon_bg)
                            .child(
                                Icon::new(file_icon(&file.name, &file.file_type))
                                    .size(px(16.))
                                    .color(icon_color),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .tw_text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.text_primary)
                                            .child(TruncatedText::new(file.name.clone())),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .font_family(theme.font_mono.clone())
                                            .text_size(px(10.))
                                            .line_height(px(15.))
                                            .text_color(theme.text_subtle)
                                            .child(format_file_size(file.size)),
                                    ),
                            )
                            .child(
                                div()
                                    .mt_1()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(11.))
                                    .line_height(px(16.5))
                                    .child(status),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap_1()
                            .children(retry)
                            .child(remove),
                    ),
            )
            .children(bar)
    }

    fn file_list(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        key: &ElementId,
        files: &[UploadFileItem],
        leaving: bool,
    ) -> Div {
        let theme = cx.theme().clone();
        let sm = window.viewport_size().width >= BREAKPOINT_SM;
        // As the list goes, its files fade with it (`exit` with `duration: 0.15`).
        let fade = if leaving {
            motion::animate_from(
                window,
                cx,
                ElementId::NamedInteger("file-upload-fade".into(), self.exits),
                1.,
                0.,
                Tween::ease_in_out(0.15),
            )
        } else {
            1.
        };

        let clear = files
            .iter()
            .any(|file| file.status == FileUploadStatus::Complete)
            .then(|| {
                let id = child_id(key, "clear");
                let (pointer, hovered) = hover(window, cx, &id);
                // `focus-ring rounded`
                let focus = keyed_focus(window, cx, child_id(&id, "focus"), true);
                let focus_shown = focus::is_focus_visible(&focus, window, cx);
                pointer
                    .track(div().id(id))
                    .track_focus(&focus)
                    .relative()
                    .rounded(theme.rounded())
                    .text_color(motion::mix_css(theme.text_subtle, theme.text_secondary, hovered))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.clear_completed(cx)))
                    // Preflight's `button { text-transform: none }`: the header's `uppercase` leaves it, and its
                    // `letter-spacing: inherit` takes the header's `tracking-wider`.
                    .flex()
                    .child(TrackedText::new("Clear Completed", TRACKING_WIDER))
                    .when(focus_shown, |button| {
                        button.child(focus::focus_ring(theme.rounded(), theme.accent_ring))
                    })
            });

        let mut rows = Vec::new();
        for file in files {
            let row_key = ElementId::NamedChild(Arc::new(key.clone()), file.id.clone());
            // `initial={{ opacity: 0, y: 10 }}`: each file comes in, those there at first too.
            let shown = motion::animate_from(window, cx, child_id(&row_key, "in"), 0., 1., Spring::GENTLE);
            let row = self
                .file_row(window, cx, file, &row_key, sm)
                .top(px(10. * (1. - shown)))
                .opacity((shown * fade).clamp(0., 1.));
            rows.push(layout_motion(
                child_id(&row_key, "layout"),
                Spring::GENTLE,
                self.layout_generation,
                div().child(row),
            ));
        }

        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_1()
                    .font_family(theme.font_mono.clone())
                    .text_size(px(11.))
                    .line_height(px(16.5))
                    .text_color(theme.text_subtle)
                    .child(TrackedText::new(format!("FILES ({})", files.len()), TRACKING_WIDER))
                    .children(clear),
            )
            .child(div().flex().flex_col().gap_2().children(rows))
    }
}

impl Render for AnimatedFileUpload {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let key = ElementId::from(("animated-file-upload", cx.entity_id().as_u64() as usize));

        let leaving = self.files.is_empty();
        if !leaving {
            let ids = self.files.iter().map(|file| &file.id);
            if ids.ne(self.shown_files.iter().map(|file| &file.id)) {
                self.layout_generation += 1;
            }
            self.shown_files = self.files.clone();
        } else if self.was_shown {
            self.exits += 1;
        }
        self.was_shown = !leaving;

        let zone = self.drop_zone(window, cx, &key);

        // `AnimatePresence mode="popLayout"`: the list comes in and goes with `springGentle`; as it goes, it is taken
        // out of the layout where it was.
        let progress = motion::presence(window, cx, child_id(&key, "list"), !leaving, Spring::GENTLE);
        let list_bounds = Measured::new(window, cx, child_id(&child_id(&key, "list"), "bounds"));
        let root_bounds = Measured::new(window, cx, child_id(&key, "bounds"));
        let list = match progress {
            None => {
                self.shown_files.clear();
                None
            }
            Some(progress) => {
                let files = self.shown_files.clone();
                let list = self
                    .file_list(window, cx, &key, &files, leaving)
                    .relative()
                    .top(px(8. * (1. - progress)))
                    .opacity(progress.clamp(0., 1.));
                Some(if leaving {
                    let (list_at, root_at) = (list_bounds.bounds_or_default(cx), root_bounds.bounds_or_default(cx));
                    div()
                        .absolute()
                        .top(list_at.origin.y - root_at.origin.y)
                        .left(list_at.origin.x - root_at.origin.x)
                        .w(list_at.size.width)
                        .child(list)
                } else {
                    div().mt_4().relative().child(list_bounds.probe()).child(list)
                })
            }
        };

        div()
            .relative()
            .w_full()
            .font_family(cx.theme().font_sans.clone())
            .child(root_bounds.probe())
            .child(zone)
            .children(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_file_size_rounds_as_to_fixed_does() {
        assert_eq!(format_file_size(0), "0 B");
        assert_eq!(format_file_size(1000), "1000 B");
        assert_eq!(format_file_size(1024), "1 KB");
        // 1.25 KB: `toFixed(1)` rounds the tie up.
        assert_eq!(format_file_size(1280), "1.3 KB");
        assert_eq!(format_file_size(1536), "1.5 KB");
        assert_eq!(format_file_size(15 * 1024 * 1024), "15 MB");
        assert_eq!(format_file_size(25 * 1024 * 1024), "25 MB");
        assert_eq!(format_file_size(3 * 1024 * 1024 * 1024), "3 GB");
        assert_eq!(format_file_size(2048 * 1024 * 1024 * 1024), "2048 GB");
    }

    #[test]
    fn accepts_follows_types_groups_and_extensions() {
        let accept = Some("image/*,application/pdf");
        assert!(accepts(accept, "a.png", "image/png"));
        assert!(accepts(accept, "a.pdf", "application/pdf"));
        assert!(!accepts(accept, "a.txt", "text/plain"));
        assert!(!accepts(accept, "a", ""));
        assert!(accepts(Some(" .PNG , .jpg"), "photo.png", "image/png"));
        assert!(!accepts(Some(".png"), "png", ""));
        assert!(accepts(None, "a", ""));
    }
}
