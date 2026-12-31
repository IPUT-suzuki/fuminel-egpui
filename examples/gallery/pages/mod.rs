//! A page for each component. Each page is a view of its own, built the first time it is picked, so a page keeps
//! its state (an open accordion, a typed text) while another is shown.
//!
//! To add one: put `<module>.rs` here with `pub fn build(window: &mut Window, cx: &mut App) -> AnyView`, declare it
//! below, and add it to [`PAGES`] where its name falls in alphabetical order.

use egpui::TailwindText;
use egpui::{ActiveTheme, Theme};
use gpui::{AnyView, App, IntoElement, ParentElement, Styled, Window, div};

mod activity_feed;
mod activity_heatmap;
mod add_tile;
mod advanced_data_table;
mod ai_agent_activity;
mod ai_image_reveal;
mod ai_response;
mod airport_matrix_clock;
mod alert;
mod animated_file_upload;
mod animated_number;
mod animated_tabs;
mod avatar_stack;
mod badge;
mod bar_chart;
mod batch_gesture_tray;
mod book_call_button;
#[cfg(not(target_arch = "wasm32"))]
mod bookshelf;
mod branching_submenu;
mod breadcrumb;
mod butterfly;
mod button;
mod calendar;
mod candlestick_chart;
mod car_smoke_page_transition;
mod chart_demo_data;
mod chat;
mod circular_orbit;
mod code_snippet_deck;
mod combobox;
mod command_menu;
mod cursor_follower;
mod data_table;
mod date_picker;
mod density_lens;
mod dependency_trace;
mod depth_corridor;
mod directional_tooltip;
mod donut_chart;
mod dot_field;
mod dot_shader;
mod drag_preview;
mod drag_to_confirm;
mod draw_checkbox;
mod dynamic_island;
mod earnings;
mod effect_controls;
mod evil_eye;
mod expandable_data_row;
mod expandable_search;
mod faq;
mod fit_text;
mod floating_action_dock;
mod focus_mode;
mod form;
mod funnel_chart;
mod glass_navbar;
mod glitch_text;
mod glyph_matrix;
mod gooey_menu;
mod gravity_particle_burst;
mod hamburger_menu;
mod icon_button;
mod inline_field;
mod interactive_area_chart;
mod interactive_timeline;
mod intro_loader;
mod ios_search_bar;
mod liquid_ripple_button;
mod liquid_toggle;
mod list_row;
mod live_line_chart;
mod loader;
mod lock_input;
mod login;
mod mac_os_folder_cards;
mod magnetic_button;
mod meteors;
mod metric_hud;
mod model_picker;
mod money_card;
mod morphing_blob;
mod morphing_button;
mod morphing_dialog;
mod morphing_icon;
mod morphing_mega_menu;
mod morphing_shape_loader;
mod neon_edge_button;
mod nimbu_mirchi;
mod not_found;
mod notification_bell;
mod notification_stack;
mod number_field;
mod orbital_loading_ring;
mod origin_dropdown;
mod otp_card;
mod otp_input;
mod package_box;
mod page_editor;
mod panel_text;
mod paper_folder;
mod particle_delete;
mod payment_receipt_printer;
mod payment_status;
mod peek_card;
mod photo_box;
mod pill_navigation;
mod plugin_card;
mod popup_menu;
mod press_button;
mod pricing;
mod product_tour;
mod profile_card;
mod prompt_input;
mod pull_to_refresh;
mod rainbow_button;
mod recovery_ledger;
mod resize_handle;
mod resume_card;
mod reveal_card;
mod rocket_party_popper;
mod schedule_planner;
mod scroll_progress_nav;
mod scrollvelocitytext;
mod search_field;
mod selection_basket;
mod setting_group;
mod setting_row;
mod settle_modal;
mod sheet;
mod shooting_stars;
mod sidebar;
mod sign_up;
mod skeleton;
mod slide_pagination;
mod small_floating_dock;
mod smart_comparison;
mod smooth_accordion;
mod sparkles_core;
mod speed_warp;
mod split_button;
mod spotlight_card;
mod spotlight_search;
mod spring_select;
mod stack_unfold_panel;
mod stacked_cards;
mod stat_card;
mod status_dot;
mod stepper;
mod sticky_note;
mod sticky_pages;
mod story_card;
mod stretch_switch;
mod tab_strip;
mod text_scramble_decoder;
mod thinking_orb;
mod torque_dial;
mod traffic_card;
mod typewriter_button;
mod undo_toast;
mod unfold_accordion;
mod velocity_toast;
mod wallet_balance;
mod wallet_card;
mod wave_slider;
mod wave_transition;
mod whiteboard;

/// A page: EasyUI's name of the component, its slug (easyui.site/components/<slug>), and how to build it.
pub struct Page {
    pub name: &'static str,
    pub slug: &'static str,
    pub build: fn(&mut Window, &mut App) -> AnyView,
}

/// The pages, in the order of EasyUI's names.
pub const PAGES: &[Page] = &[
    Page {
        name: "Activity Feed",
        slug: "activity-feed",
        build: activity_feed::build,
    },
    Page {
        name: "Activity Heatmap",
        slug: "activity-heatmap",
        build: activity_heatmap::build,
    },
    Page {
        name: "Advanced Data Table",
        slug: "advanced-data-table",
        build: advanced_data_table::build,
    },
    Page {
        name: "AI Agent Activity",
        slug: "ai-agent-activity",
        build: ai_agent_activity::build,
    },
    Page {
        name: "AI Image Reveal",
        slug: "ai-image-reveal",
        build: ai_image_reveal::build,
    },
    Page {
        name: "AI Response",
        slug: "ai-response",
        build: ai_response::build,
    },
    Page {
        name: "Airport Matrix Clock",
        slug: "airport-matrix-clock",
        build: airport_matrix_clock::build,
    },
    Page {
        name: "Alert",
        slug: "alert",
        build: alert::build,
    },
    Page {
        name: "Animated File Upload",
        slug: "animated-file-upload",
        build: animated_file_upload::build,
    },
    Page {
        name: "Animated Number Morph",
        slug: "animated-number",
        build: animated_number::build,
    },
    Page {
        name: "Animated Tabs",
        slug: "animated-tabs",
        build: animated_tabs::build,
    },
    Page {
        name: "Avatar Stack",
        slug: "avatar-stack",
        build: avatar_stack::build,
    },
    Page {
        name: "Badge",
        slug: "badge",
        build: badge::build,
    },
    Page {
        name: "Bar Chart",
        slug: "bar-chart",
        build: bar_chart::build,
    },
    Page {
        name: "Batch Gesture Tray",
        slug: "batch-gesture-tray",
        build: batch_gesture_tray::build,
    },
    Page {
        name: "Book Call Button",
        slug: "book-call-button",
        build: book_call_button::build,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Page {
        name: "Bookshelf",
        slug: "bookshelf",
        build: bookshelf::build,
    },
    Page {
        name: "Branching Submenu",
        slug: "branching-submenu",
        build: branching_submenu::build,
    },
    Page {
        name: "Breadcrumb",
        slug: "breadcrumb",
        build: breadcrumb::build,
    },
    Page {
        name: "Butterfly",
        slug: "butterfly",
        build: butterfly::build,
    },
    Page {
        name: "Button",
        slug: "button",
        build: button::build,
    },
    Page {
        name: "Calendar",
        slug: "calendar",
        build: calendar::build,
    },
    Page {
        name: "Candlestick Chart",
        slug: "candlestick-chart",
        build: candlestick_chart::build,
    },
    Page {
        name: "Car Smoke Page Transition",
        slug: "car-smoke-page-transition",
        build: car_smoke_page_transition::build,
    },
    Page {
        name: "Chat",
        slug: "chat",
        build: chat::build,
    },
    Page {
        name: "Circular Orbit",
        slug: "circular-orbit",
        build: circular_orbit::build,
    },
    Page {
        name: "Code Snippet Deck",
        slug: "code-snippet-deck",
        build: code_snippet_deck::build,
    },
    Page {
        name: "Combobox",
        slug: "combobox",
        build: combobox::build,
    },
    Page {
        name: "Command Menu",
        slug: "command-menu",
        build: command_menu::build,
    },
    Page {
        name: "Cursor Follower",
        slug: "cursor-follower",
        build: cursor_follower::build,
    },
    Page {
        name: "Data Table",
        slug: "data-table",
        build: data_table::build,
    },
    Page {
        name: "Date Picker",
        slug: "date-picker",
        build: date_picker::build,
    },
    Page {
        name: "Density Lens",
        slug: "density-lens",
        build: density_lens::build,
    },
    Page {
        name: "Dependency Trace",
        slug: "dependency-trace",
        build: dependency_trace::build,
    },
    Page {
        name: "Depth Corridor",
        slug: "depth-corridor",
        build: depth_corridor::build,
    },
    Page {
        name: "DirectionalTooltip",
        slug: "directional-tooltip",
        build: directional_tooltip::build,
    },
    Page {
        name: "Donut Chart",
        slug: "donut-chart",
        build: donut_chart::build,
    },
    Page {
        name: "Dot Field",
        slug: "dot-field",
        build: dot_field::build,
    },
    Page {
        name: "Dot Shader",
        slug: "dot-shader",
        build: dot_shader::build,
    },
    Page {
        name: "Drag Preview",
        slug: "drag-preview",
        build: drag_preview::build,
    },
    Page {
        name: "Drag to Confirm",
        slug: "drag-to-confirm",
        build: drag_to_confirm::build,
    },
    Page {
        name: "DrawCheckbox",
        slug: "draw-checkbox",
        build: draw_checkbox::build,
    },
    Page {
        name: "Dynamic Island",
        slug: "dynamic-island",
        build: dynamic_island::build,
    },
    Page {
        name: "Earnings",
        slug: "earnings",
        build: earnings::build,
    },
    Page {
        name: "Evil Eye",
        slug: "evil-eye",
        build: evil_eye::build,
    },
    Page {
        name: "Expandable Data Row",
        slug: "expandable-data-row",
        build: expandable_data_row::build,
    },
    Page {
        name: "Expandable Search",
        slug: "expandable-search",
        build: expandable_search::build,
    },
    Page {
        name: "FAQ",
        slug: "faq",
        build: faq::build,
    },
    Page {
        name: "Fit Text",
        slug: "fit-text",
        build: fit_text::build,
    },
    Page {
        name: "Floating Action Dock",
        slug: "floating-action-dock",
        build: floating_action_dock::build,
    },
    Page {
        name: "Focus Mode",
        slug: "focus-mode",
        build: focus_mode::build,
    },
    Page {
        name: "Form",
        slug: "form",
        build: form::build,
    },
    Page {
        name: "Funnel Chart",
        slug: "funnel-chart",
        build: funnel_chart::build,
    },
    Page {
        name: "Glass Navbar",
        slug: "glass-navbar",
        build: glass_navbar::build,
    },
    Page {
        name: "Glitch Text",
        slug: "glitch-text",
        build: glitch_text::build,
    },
    Page {
        name: "Glyph Matrix",
        slug: "glyph-matrix",
        build: glyph_matrix::build,
    },
    Page {
        name: "Gooey Menu",
        slug: "gooey-menu",
        build: gooey_menu::build,
    },
    Page {
        name: "Gravity Particle Burst",
        slug: "gravity-particle-burst",
        build: gravity_particle_burst::build,
    },
    Page {
        name: "Hamburger Menu",
        slug: "hamburger-menu",
        build: hamburger_menu::build,
    },
    Page {
        name: "Icon Button",
        slug: "icon-button",
        build: icon_button::build,
    },
    Page {
        name: "Inline Field",
        slug: "inline-field",
        build: inline_field::build,
    },
    Page {
        name: "Interactive Area Chart",
        slug: "interactive-area-chart",
        build: interactive_area_chart::build,
    },
    Page {
        name: "Interactive Timeline",
        slug: "interactive-timeline",
        build: interactive_timeline::build,
    },
    Page {
        name: "Intro Loader",
        slug: "intro-loader",
        build: intro_loader::build,
    },
    Page {
        name: "iOS-style Search Bar",
        slug: "ios-search-bar",
        build: ios_search_bar::build,
    },
    Page {
        name: "Liquid Ripple Button",
        slug: "liquid-ripple-button",
        build: liquid_ripple_button::build,
    },
    Page {
        name: "Liquid Toggle",
        slug: "liquid-toggle",
        build: liquid_toggle::build,
    },
    Page {
        name: "List Row",
        slug: "list-row",
        build: list_row::build,
    },
    Page {
        name: "Live Line Chart",
        slug: "live-line-chart",
        build: live_line_chart::build,
    },
    Page {
        name: "Loader",
        slug: "loader",
        build: loader::build,
    },
    Page {
        name: "LockInput",
        slug: "lock-input",
        build: lock_input::build,
    },
    Page {
        name: "Login",
        slug: "login",
        build: login::build,
    },
    Page {
        name: "macOS Folder Cards",
        slug: "mac-os-folder-cards",
        build: mac_os_folder_cards::build,
    },
    Page {
        name: "Magnetic Button",
        slug: "magnetic-button",
        build: magnetic_button::build,
    },
    Page {
        name: "Meteors",
        slug: "meteors",
        build: meteors::build,
    },
    Page {
        name: "Metric HUD",
        slug: "metric-hud",
        build: metric_hud::build,
    },
    Page {
        name: "Model Picker",
        slug: "model-picker",
        build: model_picker::build,
    },
    Page {
        name: "Money Card",
        slug: "money-card",
        build: money_card::build,
    },
    Page {
        name: "Morphing Blob",
        slug: "morphing-blob",
        build: morphing_blob::build,
    },
    Page {
        name: "Morphing Button",
        slug: "morphing-button",
        build: morphing_button::build,
    },
    Page {
        name: "Morphing Dialog",
        slug: "morphing-dialog",
        build: morphing_dialog::build,
    },
    Page {
        name: "Morphing Icon",
        slug: "morphing-icon",
        build: morphing_icon::build,
    },
    Page {
        name: "Morphing Mega Menu",
        slug: "morphing-mega-menu",
        build: morphing_mega_menu::build,
    },
    Page {
        name: "Morphing Shape Loader",
        slug: "morphing-shape-loader",
        build: morphing_shape_loader::build,
    },
    Page {
        name: "Neon Edge Button",
        slug: "neon-edge-button",
        build: neon_edge_button::build,
    },
    Page {
        name: "Nimbu Mirchi",
        slug: "nimbu-mirchi",
        build: nimbu_mirchi::build,
    },
    Page {
        name: "Not Found",
        slug: "not-found",
        build: not_found::build,
    },
    Page {
        name: "Notification Bell",
        slug: "notification-bell",
        build: notification_bell::build,
    },
    Page {
        name: "Notification Stack",
        slug: "notification-stack",
        build: notification_stack::build,
    },
    Page {
        name: "Number Field",
        slug: "number-field",
        build: number_field::build,
    },
    Page {
        name: "Orbital Loading Ring",
        slug: "orbital-loading-ring",
        build: orbital_loading_ring::build,
    },
    Page {
        name: "OriginDropdown",
        slug: "origin-dropdown",
        build: origin_dropdown::build,
    },
    Page {
        name: "OTP Card",
        slug: "otp-card",
        build: otp_card::build,
    },
    Page {
        name: "OTP Input",
        slug: "otp-input",
        build: otp_input::build,
    },
    Page {
        name: "Package Box",
        slug: "package-box",
        build: package_box::build,
    },
    Page {
        name: "Page Editor",
        slug: "page-editor",
        build: page_editor::build,
    },
    Page {
        name: "Panel Text",
        slug: "panel-text",
        build: panel_text::build,
    },
    Page {
        name: "Paper Folder",
        slug: "paper-folder",
        build: paper_folder::build,
    },
    Page {
        name: "Particle Delete",
        slug: "particle-delete",
        build: particle_delete::build,
    },
    Page {
        name: "Payment Receipt Printer",
        slug: "payment-receipt-printer",
        build: payment_receipt_printer::build,
    },
    Page {
        name: "Payment Status",
        slug: "payment-status",
        build: payment_status::build,
    },
    Page {
        name: "Peek Card",
        slug: "peek-card",
        build: peek_card::build,
    },
    Page {
        name: "Photo Box",
        slug: "photo-box",
        build: photo_box::build,
    },
    Page {
        name: "Pill Navigation",
        slug: "pill-navigation",
        build: pill_navigation::build,
    },
    Page {
        name: "Plugin Card",
        slug: "plugin-card",
        build: plugin_card::build,
    },
    Page {
        name: "Popup Menu",
        slug: "popup-menu",
        build: popup_menu::build,
    },
    Page {
        name: "PressButton",
        slug: "press-button",
        build: press_button::build,
    },
    Page {
        name: "Pricing",
        slug: "pricing",
        build: pricing::build,
    },
    Page {
        name: "Product Tour",
        slug: "product-tour",
        build: product_tour::build,
    },
    Page {
        name: "Profile Card",
        slug: "profile-card",
        build: profile_card::build,
    },
    Page {
        name: "Prompt Input",
        slug: "prompt-input",
        build: prompt_input::build,
    },
    Page {
        name: "Pull to Refresh",
        slug: "pull-to-refresh",
        build: pull_to_refresh::build,
    },
    Page {
        name: "Rainbow Button",
        slug: "rainbow-button",
        build: rainbow_button::build,
    },
    Page {
        name: "Recovery Ledger",
        slug: "recovery-ledger",
        build: recovery_ledger::build,
    },
    Page {
        name: "Resize Handle",
        slug: "resize-handle",
        build: resize_handle::build,
    },
    Page {
        name: "Resume Card",
        slug: "resume-card",
        build: resume_card::build,
    },
    Page {
        name: "Add Tile",
        slug: "add-tile",
        build: add_tile::build,
    },
    Page {
        name: "Reveal Card",
        slug: "reveal-card",
        build: reveal_card::build,
    },
    Page {
        name: "Rocket Party Popper",
        slug: "rocket-party-popper",
        build: rocket_party_popper::build,
    },
    Page {
        name: "Schedule Planner",
        slug: "schedule-planner",
        build: schedule_planner::build,
    },
    Page {
        name: "Scroll Progress Navigation",
        slug: "scroll-progress-nav",
        build: scroll_progress_nav::build,
    },
    Page {
        name: "Scroll Velocity Text",
        slug: "scrollvelocitytext",
        build: scrollvelocitytext::build,
    },
    Page {
        name: "Search Field",
        slug: "search-field",
        build: search_field::build,
    },
    Page {
        name: "Selection Basket",
        slug: "selection-basket",
        build: selection_basket::build,
    },
    Page {
        name: "Setting Group",
        slug: "setting-group",
        build: setting_group::build,
    },
    Page {
        name: "Setting Row",
        slug: "setting-row",
        build: setting_row::build,
    },
    Page {
        name: "SettleModal",
        slug: "settle-modal",
        build: settle_modal::build,
    },
    Page {
        name: "Sheet",
        slug: "sheet",
        build: sheet::build,
    },
    Page {
        name: "Shooting Stars",
        slug: "shooting-stars",
        build: shooting_stars::build,
    },
    Page {
        name: "Sidebar",
        slug: "sidebar",
        build: sidebar::build,
    },
    Page {
        name: "Sign Up",
        slug: "sign-up",
        build: sign_up::build,
    },
    Page {
        name: "Skeleton",
        slug: "skeleton",
        build: skeleton::build,
    },
    Page {
        name: "SlidePagination",
        slug: "slide-pagination",
        build: slide_pagination::build,
    },
    Page {
        name: "Small Floating Dock",
        slug: "small-floating-dock",
        build: small_floating_dock::build,
    },
    Page {
        name: "Smart Comparison",
        slug: "smart-comparison",
        build: smart_comparison::build,
    },
    Page {
        name: "Smooth Accordion",
        slug: "smooth-accordion",
        build: smooth_accordion::build,
    },
    Page {
        name: "Sparkles Core",
        slug: "sparkles-core",
        build: sparkles_core::build,
    },
    Page {
        name: "Speed Warp",
        slug: "speed-warp",
        build: speed_warp::build,
    },
    Page {
        name: "Split Button",
        slug: "split-button",
        build: split_button::build,
    },
    Page {
        name: "Spotlight Card",
        slug: "spotlight-card",
        build: spotlight_card::build,
    },
    Page {
        name: "Spotlight Search",
        slug: "spotlight-search",
        build: spotlight_search::build,
    },
    Page {
        name: "SpringSelect",
        slug: "spring-select",
        build: spring_select::build,
    },
    Page {
        name: "Stack Unfold Panel",
        slug: "stack-unfold-panel",
        build: stack_unfold_panel::build,
    },
    Page {
        name: "Stacked Cards",
        slug: "stacked-cards",
        build: stacked_cards::build,
    },
    Page {
        name: "Stat Card",
        slug: "stat-card",
        build: stat_card::build,
    },
    Page {
        name: "Status Dot",
        slug: "status-dot",
        build: status_dot::build,
    },
    Page {
        name: "Stepper",
        slug: "stepper",
        build: stepper::build,
    },
    Page {
        name: "Sticky Note",
        slug: "sticky-note",
        build: sticky_note::build,
    },
    Page {
        name: "Sticky Pages",
        slug: "sticky-pages",
        build: sticky_pages::build,
    },
    Page {
        name: "Story Cards",
        slug: "story-card",
        build: story_card::build,
    },
    Page {
        name: "StretchSwitch",
        slug: "stretch-switch",
        build: stretch_switch::build,
    },
    Page {
        name: "Tab Strip",
        slug: "tab-strip",
        build: tab_strip::build,
    },
    Page {
        name: "Text Scramble Decoder",
        slug: "text-scramble-decoder",
        build: text_scramble_decoder::build,
    },
    Page {
        name: "Thinking Orb",
        slug: "thinking-orb",
        build: thinking_orb::build,
    },
    Page {
        name: "Torque Dial",
        slug: "torque-dial",
        build: torque_dial::build,
    },
    Page {
        name: "Traffic Card",
        slug: "traffic-card",
        build: traffic_card::build,
    },
    Page {
        name: "Typewriter Button",
        slug: "typewriter-button",
        build: typewriter_button::build,
    },
    Page {
        name: "Undo Toast",
        slug: "undo-toast",
        build: undo_toast::build,
    },
    Page {
        name: "UnfoldAccordion",
        slug: "unfold-accordion",
        build: unfold_accordion::build,
    },
    Page {
        name: "VelocityToast",
        slug: "velocity-toast",
        build: velocity_toast::build,
    },
    Page {
        name: "Wallet Balance",
        slug: "wallet-balance",
        build: wallet_balance::build,
    },
    Page {
        name: "Wallet Card",
        slug: "wallet-card",
        build: wallet_card::build,
    },
    Page {
        name: "Wave Slider",
        slug: "wave-slider",
        build: wave_slider::build,
    },
    Page {
        name: "Wave Transition",
        slug: "wave-transition",
        build: wave_transition::build,
    },
    Page {
        name: "Whiteboard",
        slug: "whiteboard",
        build: whiteboard::build,
    },
];

/// A titled part of a page.
pub fn section(title: &'static str, cx: &App, content: impl IntoElement) -> impl IntoElement {
    let theme: &Theme = cx.theme();
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(div().tw_text_sm().text_color(theme.text_muted).child(title))
        .child(content)
}

/// Things in a row that wraps.
pub fn row(items: impl IntoIterator<Item = impl IntoElement>) -> impl IntoElement {
    div().flex().flex_wrap().items_center().gap_3().children(items)
}

/// The column the sections of a page stack in, as wide as the Preview panel's stage: each section is as wide as
/// its content, in the middle, as the panel puts a demo.
pub fn page() -> gpui::Div {
    div().w_full().flex().flex_col().items_center().gap_8()
}
