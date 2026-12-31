//! [EasyUI](https://easyui.site)'s components, rebuilt for [GPUI](https://www.gpui.rs/).
//!
//! Each EasyUI component is a module named after it (`button` for Button, `smooth_accordion` for Smooth
//! Accordion), and its main type is also at the crate's root.
//!
//! Before opening a window, call [`init`] (EasyUI's fonts), and give GPUI [`Assets`] (Lucide's icons). The app comes
//! from GPUI's `gpui_platform` crate, with its `font-kit` feature for macOS to draw text:
//!
//! ```no_run
//! gpui_platform::application().with_assets(egpui::Assets).run(|cx: &mut gpui::App| {
//!     egpui::init(cx);
//!     // open the window
//! });
//! ```
//!
//! The window's root element gives the components what a browser's page gives EasyUI's:
//!
//! - the font and the line height, which the components inherit: EasyUI sets Geist on the page, and Tailwind a line
//!   height of 1.5 on `html`;
//! - the focus as a browser moves it: Tab and Shift+Tab among the components' buttons and fields, and back to the
//!   page on a click on nothing focusable ([`focus::root`]). The root needs a focus handle of its own, focused when the
//!   window opens, so that it gets the keys while no component has the focus.
//!
//! ```no_run
//! use egpui::ActiveTheme;
//! use gpui::{FocusHandle, Styled, relative};
//! # fn root(focus: &FocusHandle, cx: &mut gpui::App) -> impl gpui::IntoElement {
//! let root = gpui::div()
//!     .size_full()
//!     .font_family(cx.theme().font_sans.clone())
//!     .line_height(relative(1.5));
//! egpui::focus::root(root, focus, cx)
//! # }
//! ```
//!
//! The components read their colors from the [`Theme`] set as GPUI's global, and fall back to EasyUI's dark palette
//! when none is set. To use the light palette, or colors of your own:
//!
//! ```no_run
//! # fn setup(cx: &mut gpui::App) {
//! cx.set_global(egpui::Theme::light());
//! # }
//! ```
//!
//! Give the element that holds a component a width the layout knows, such as `.w_full()` on a scrolling `div` in a
//! `.flex_col()`. GPUI's layout engine (taffy 0.9) lays out the children of a flex element whose width it has not
//! worked out at the whole width it may take, before the element's `max_w` narrows it, and then keeps the heights it
//! found. A component with a `max_w` (EasyUI's Login card is `max-w-md`) would cut or overlap its wrapped text.
//!
//! A line of text is 2 to 3% longer than on easyui.site. EasyUI's page sets `letter-spacing: -0.011em`
//! (`--tracking-body`) on `body` and `p`: on the 16px body that is -0.176px, which the text inside inherits as it
//! is. `h1`, `h2` and `h3` take -0.035em, -0.028em and -0.02em. GPUI has no letter spacing, and the components leave
//! this spacing out: "Forever" in 14px Geist is 48.13px wide here and 46.91px there. The `tracking-*` classes of a
//! component are drawn by [`text::TrackedText`].
#![warn(missing_docs)]

mod assets;
mod auth_card;
mod card_canvas;
mod catalog;
mod hanging;
pub mod hover;
pub mod icon;
mod icon_names;
mod layout;
pub mod layout_motion;
pub mod motion;
mod nav_layout;
mod overlay;
mod path_icon;
mod photo;
mod pointer;
mod pressable;
pub mod scrollbar;
mod showcase;
pub mod tailwind;
pub mod text;
pub mod theme;
mod truncate;
mod vector;

pub mod activity_feed;
pub mod activity_heatmap;
pub mod add_tile;
pub mod advanced_data_table;
pub mod ai_agent_activity;
pub mod ai_image_reveal;
pub mod ai_response;
pub mod airport_matrix_clock;
pub mod alert;
pub mod animated_file_upload;
pub mod animated_number;
pub mod animated_tabs;
pub mod avatar_stack;
pub mod badge;
pub mod bar_chart;
pub mod batch_gesture_tray;
pub mod book_call_button;
pub mod bookshelf;
pub mod branching_submenu;
pub mod breadcrumb;
pub mod butterfly;
pub mod button;
pub mod calendar;
pub mod candlestick_chart;
mod canvas_2d;
pub mod car_smoke_page_transition;
pub mod chart;
pub mod chat;
pub mod circular_orbit;
pub mod code_snippet_deck;
pub mod combobox;
pub mod command_menu;
pub mod cursor_follower;
mod data;
pub mod data_table;
pub mod date_picker;
pub mod density_lens;
pub mod dependency_trace;
pub mod depth_corridor;
pub mod dialog;
pub mod directional_tooltip;
pub mod donut_chart;
pub mod dot_field;
pub mod dot_shader;
pub mod drag_preview;
pub mod drag_to_confirm;
pub mod draw_checkbox;
pub mod dynamic_island;
pub mod earnings;
pub mod evil_eye;
pub mod expandable_data_row;
pub mod expandable_search;
pub mod faq;
pub mod fit_text;
pub mod floating_action_dock;
pub mod focus;
pub mod focus_mode;
pub mod form;
pub mod funnel_chart;
pub mod glass_navbar;
pub mod glitch_text;
pub mod glyph_matrix;
pub mod gooey_menu;
pub mod gravity_particle_burst;
pub mod hamburger_menu;
mod html_title;
pub mod icon_button;
pub mod inline_field;
pub mod interactive_area_chart;
pub mod interactive_timeline;
pub mod intro_loader;
pub mod ios_search_bar;
pub mod liquid_ripple_button;
pub mod liquid_toggle;
pub mod list_row;
pub mod live_line_chart;
pub mod loader;
pub mod lock_input;
pub mod login;
pub mod mac_os_folder_cards;
pub mod magnetic_button;
pub mod meteors;
pub mod metric_hud;
pub mod model_picker;
pub mod money_card;
pub mod morphing_blob;
pub mod morphing_button;
pub mod morphing_dialog;
pub mod morphing_icon;
pub mod morphing_mega_menu;
pub mod morphing_shape_loader;
pub mod neon_edge_button;
pub mod nimbu_mirchi;
pub mod not_found;
pub mod notification_bell;
pub mod notification_stack;
pub mod number_field;
pub mod orbital_loading_ring;
pub mod origin_dropdown;
pub mod otp_card;
pub mod otp_input;
pub mod package_box;
pub mod page_editor;
pub mod panel_text;
pub mod paper_folder;
pub mod particle_delete;
pub mod payment_receipt_printer;
pub mod payment_status;
pub mod peek_card;
pub mod photo_box;
pub mod pill_navigation;
pub mod plugin_card;
pub mod popup_menu;
pub mod press_button;
pub mod pricing;
pub mod product_tour;
pub mod profile_card;
pub mod prompt_input;
pub mod pull_to_refresh;
pub mod rainbow_button;
pub mod recovery_ledger;
pub mod resize_handle;
pub mod resume_card;
pub mod reveal_card;
pub mod rocket_party_popper;
pub mod schedule_planner;
pub mod scroll_progress_nav;
pub mod scrollvelocitytext;
pub mod search_field;
pub mod selection_basket;
pub mod setting_group;
pub mod setting_row;
pub mod settle_modal;
pub mod sheet;
pub mod shooting_stars;
pub mod sidebar;
pub mod sign_up;
pub mod skeleton;
pub mod slide_pagination;
pub mod small_floating_dock;
pub mod smart_comparison;
pub mod smooth_accordion;
pub mod sparkles_core;
pub mod speed_warp;
pub mod split_button;
pub mod spotlight_card;
pub mod spotlight_search;
pub mod spring_select;
pub mod stack_unfold_panel;
pub mod stacked_cards;
pub mod stat_card;
pub mod status_dot;
pub mod stepper;
pub mod sticky_note;
pub mod sticky_pages;
pub mod story_card;
pub mod stretch_switch;
mod svg_path;
pub mod tab_strip;
pub mod text_input;
pub mod text_scramble_decoder;
pub mod thinking_orb;
pub mod torque_dial;
pub mod traffic_card;
pub mod typewriter_button;
pub mod undo_toast;
pub mod unfold_accordion;
pub mod velocity_toast;
pub mod wallet_balance;
pub mod wallet_card;
pub mod wave_slider;
pub mod wave_transition;
pub mod whiteboard;

pub use assets::{Assets, init};
pub use icon::{Icon, IconName};
pub use tailwind::{TailwindShadow, TailwindText};
pub use text::TrackedText;
pub use theme::{ActiveTheme, Appearance, Theme};

pub use activity_feed::ActivityFeed;
pub use activity_heatmap::{ActivityHeatmap, ActivityHeatmapColors, HeatDay, HeatmapMode};
pub use add_tile::AddTile;
pub use advanced_data_table::{AdvancedDataTable, AdvancedDataTableRow, ColumnDef};
pub use ai_agent_activity::{
    AIAgentActivity, AIAgentActivityColors, AIAgentActivityMetrics, AIAgentActivityVariant, ActivityStatus,
    ActivityType, ActivityValue, AgentActivityDetails, AgentActivityIndicator, AgentActivityItemData, JsonValue,
};
pub use ai_image_reveal::AIImageReveal;
pub use ai_response::{AIResponse, AIResponseSource, AIResponseStatus};
pub use airport_matrix_clock::{AirportMatrixCity, AirportMatrixClock, AirportMatrixCountry, AirportMatrixFormat};
pub use alert::{Alert, AlertDescription, AlertTitle, AlertTone};
pub use animated_file_upload::AnimatedFileUpload;
pub use animated_number::AnimatedNumber;
pub use animated_tabs::{AnimatedTabs, AnimatedTabsColors, AnimatedTabsMetrics, AnimatedTabsVariant, TabItem};
pub use avatar_stack::{
    AvatarStack, AvatarStackColors, AvatarStackItem, AvatarStackMetrics, AvatarStackOverlap, AvatarStackSize,
    AvatarStackTooltipMotion,
};
pub use badge::{Badge, BadgeColors, BadgeTone, BadgeVariant};
pub use bar_chart::{BarChart, BarChartLabels, BarChartVariant, BarDatum, BarSeries};
pub use batch_gesture_tray::{BatchAction, BatchActionColor, BatchGestureTray, BatchItem};
pub use book_call_button::BookCallButton;
pub use bookshelf::{BookItem, BookTypeface, Bookshelf, CloseBook};
pub use branching_submenu::{BranchingSubmenu, BranchingSubmenuChild, BranchingSubmenuItem};
pub use breadcrumb::{Breadcrumb, BreadcrumbItem, BreadcrumbSeparator};
pub use butterfly::{AsciiSide, Butterfly, ButterflyBehavior, ButterflyVariant};
pub use button::{Button, ButtonSize, ButtonVariant};
pub use calendar::{Calendar, CalendarDate, CalendarMode, CalendarOptions, DateRange, WeekStart};
pub use candlestick_chart::{
    CandlestickBar, CandlestickChart, CandlestickChartLabels, CandlestickChartTheme, CandlestickLocale,
    CandlestickTime, CandlestickTimeframe,
};
pub use car_smoke_page_transition::{CarDirection, CarSize, CarSmokePageTransition, CarVerticalPosition, SmokeDensity};
pub use chat::{
    Chat, ChatAttachment, ChatAttachmentKind, ChatConversationThread, ChatMessageItem, MessageRole, MessageStatus,
};
pub use circular_orbit::{CircularOrbit, OrbitItem};
pub use code_snippet_deck::{
    CodeSnippetDeck, SnippetItem, SnippetParameter, SnippetParameterType, SnippetParams, SnippetValue,
};
pub use combobox::{Combobox, ComboboxAlign, ComboboxColors, ComboboxOption};
pub use command_menu::CommandMenu;
pub use cursor_follower::CursorFollower;
pub use data_table::{DataTable, DataTableColumn, DataTableLabels, DataTableRow, DeltaPill, Sparkline};
pub use date_picker::{DatePicker, DatePickerAlign, DatePickerSide, DateRangePicker};
pub use density_lens::{DensityLens, LensPosition, LensShape};
pub use dependency_trace::{DependencyTrace, TraceConnection, TraceNode, TraceNodeType};
pub use depth_corridor::{DepthCorridor, DepthLayer};
pub use dialog::{Dialog, DialogPlacement};
pub use directional_tooltip::{DirectionalTooltip, TooltipAlign, TooltipSide};
pub use donut_chart::{DonutChart, DonutChartVariant, DonutDatum};
pub use dot_field::DotField;
pub use dot_shader::DotShader;
pub use drag_preview::{DragChip, DropHighlight};
pub use drag_to_confirm::{DragConfirmActionType, DragConfirmSize, DragConfirmVariant, DragToConfirm};
pub use draw_checkbox::DrawCheckbox;
pub use dynamic_island::{
    DynamicIsland, DynamicIslandMetadataItem, DynamicIslandSocialItem, DynamicIslandSocialPlatform, DynamicIslandState,
};
pub use earnings::{Earnings, EarningsPayout, EarningsPeriod, EarningsSource};
pub use evil_eye::EvilEye;
pub use expandable_data_row::{
    DataRowActivity, DataRowItem, DataRowMetadata, DataRowStatus, DataRowUser, ExpandableDataRow,
};
pub use expandable_search::ExpandableSearch;
pub use faq::{FAQ, FAQIconStyle, FAQItem, FAQVariant};
pub use fit_text::fit_text;
pub use floating_action_dock::{DockItem, FloatingActionDock};
pub use focus_mode::{FocusMode, FocusModeItem};
pub use form::{Form, FormControl, FormDescription, FormItem, FormLabel, FormMessage};
pub use funnel_chart::{FunnelChart, FunnelStage};
pub use glass_navbar::{GlassNavbar, GlassNavbarVariant, NavItem};
pub use glitch_text::{GlitchIntensity, GlitchText, GlitchTrigger, GlitchVariant};
pub use glyph_matrix::{GlyphMatrix, GlyphText};
pub use gooey_menu::{GooeyMenu, GooeyMenuAlign, GooeyOptionColor};
pub use gravity_particle_burst::GravityParticleBurst;
pub use hamburger_menu::HamburgerMenu;
pub use icon_button::{IconButton, IconButtonSize};
pub use inline_field::InlineField;
pub use interactive_area_chart::{AreaGoodWhen, ChartPoint, InteractiveAreaChart};
pub use interactive_timeline::InteractiveTimeline;
pub use intro_loader::{GreetingItem, IntroLoader};
pub use ios_search_bar::{IOSSearchBar, IOSSearchBarColors, IOSSearchBarMetrics, IOSSearchBarMotion};
pub use liquid_ripple_button::{LiquidRippleButton, LiquidRippleButtonVariant};
pub use liquid_toggle::LiquidToggle;
pub use list_row::ListRow;
pub use live_line_chart::{LiveLineChart, LivePush};
pub use loader::{Loader, LoaderVariant};
pub use lock_input::LockInput;
pub use login::{Login, LoginFormData, SocialProvider};
pub use mac_os_folder_cards::{MacOSFolderCardItem, MacOSFolderCards};
pub use magnetic_button::{MagneticButton, MagneticButtonSize, MagneticButtonVariant};
pub use meteors::Meteors;
pub use metric_hud::{MetricDelta, MetricHUD, MetricItem, MetricStatus, MetricTrend};
pub use model_picker::{AIModel, ModelBrand, ModelPicker, ModelPickerVariant};
pub use money_card::MoneyCard;
pub use morphing_blob::MorphingBlob;
pub use morphing_button::{MorphingButton, MorphingButtonStatus, MorphingButtonVariant};
pub use morphing_dialog::{MorphingDialog, OpenDialog};
pub use morphing_icon::MorphingIcon;
pub use morphing_mega_menu::{MegaMenuItem, MenuIcon, MenuLink, MorphingMegaMenu};
pub use morphing_shape_loader::{MorphingShapeLoader, ShapeKind};
pub use neon_edge_button::NeonEdgeButton;
pub use nimbu_mirchi::NimbuMirchi;
pub use not_found::{NotFound, NotFoundIllustration, NotFoundSuggestion};
pub use notification_bell::NotificationBell;
pub use notification_stack::{
    NotificationFocus, NotificationStack, NotificationStackColors, NotificationStackLabels, NotificationStackMetrics,
    NotificationStackSelectors, StackLayout,
};
pub use number_field::NumberField;
pub use orbital_loading_ring::{OrbitalLoadingRing, OrbitalVariant};
pub use origin_dropdown::{DropdownSide, OriginDropdown, OriginDropdownItem};
pub use otp_card::{OTPCard, OTPCardStatus, OTPCardTexts};
pub use otp_input::{OTPInput, OTPInputColors, OTPInputMetrics, OTPInputSelectors};
pub use package_box::{PackageBox, PackageBoxColors, PackageSlip, PackageSlipItem};
pub use page_editor::{
    Block, BlockKind, Line, LineColor, LineStyle, PageColumn, PageEditor, PageEditorEvent, PageWords,
};
pub use panel_text::{PanelEmpty, PanelHeading, PanelNote};
pub use paper_folder::{PaperFolder, PaperFolderSwatch, PaperFolderTone};
pub use particle_delete::{
    DissolveDirection, ParticleDelete, ParticleDeleteContainer, ParticleDeleteHandle, ParticleDeleteIcon,
    ParticleDeleteItem, ParticleDeleteOptions,
};
pub use payment_receipt_printer::{PaperTheme, PaymentReceiptPrinter, ReceiptAmount, ReceiptItem, ReceiptStatus};
pub use payment_status::{PaymentLifecycleStatus, PaymentStatus};
pub use peek_card::{PeekAlign, PeekCard, PeekCardColors, PeekCardMetrics, PeekCardMotion, PeekPlacement};
pub use photo_box::{PhotoArt, PhotoBox, PhotoPrint};
pub use pill_navigation::{PillNavigation, PillNavigationChange, PillNavigationItem, PillSubItem};
pub use plugin_card::PluginCard;
pub use popup_menu::{PopupMenu, PopupMenuItem};
pub use press_button::{PressButton, PressButtonSize, PressButtonVariant};
pub use pricing::{Pricing, PricingColumns, PricingFeature, PricingTier};
pub use product_tour::{ProductTour, TourCloseReason, TourPlacement, TourStep, TourTarget};
pub use profile_card::ProfileCard;
pub use prompt_input::{
    PromptChip, PromptChips, PromptChipsColors, PromptChipsMetrics, PromptChipsSelectors, PromptField, PromptFrame,
    PromptFrameColors, PromptFrameMetrics, PromptFrameSelectors, PromptGlow, PromptGlowColors, PromptGlowMetrics,
    PromptGlowStyle, PromptInput, PromptModel, PromptModelList, PromptModelListColors, PromptModelListMetrics,
    PromptModelListPlacement, PromptModelListSelectors, PromptModelRow, PromptRingState, PromptSendButton,
    PromptSendButtonColors, PromptSendButtonMetrics, PromptSendButtonSelectors, PromptStrings, PromptSubmit,
    PromptSuggestionRow, PromptSuggestions, PromptSuggestionsColors, PromptSuggestionsMetrics,
    PromptSuggestionsSelectors, PromptToolButton, PromptToolButtonColors, PromptToolButtonMetrics,
    PromptToolButtonSelectors, PromptToolState,
};
pub use pull_to_refresh::{
    FinancialAction, FinancialDataPoint, FinancialStatsCard, PullState, PullStatus, PullToRefresh,
};
pub use rainbow_button::{RainbowButton, RainbowButtonSize, RainbowButtonVariant};
pub use recovery_ledger::{LedgerDetails, LedgerEntry, LedgerVariant, RecoveryLedger};
pub use resize_handle::ResizeHandle;
pub use resume_card::ResumeCard;
pub use reveal_card::RevealCard;
pub use rocket_party_popper::RocketPartyPopper;
pub use schedule_planner::{SchedulePlanner, ScheduleTask, ScheduleTaskColor, ScheduleViewMode};
pub use scroll_progress_nav::{NavSectionItem, ScrollProgressNav, ScrollProgressNavMode, ScrollProgressNavPosition};
pub use scrollvelocitytext::ScrollVelocityText;
pub use search_field::SearchField;
pub use selection_basket::{SelectionAction, SelectionActionVariant, SelectionBasket, SelectionBasketMode};
pub use setting_group::SettingGroup;
pub use setting_row::SettingRow;
pub use settle_modal::{SettleModal, SettleModalSize};
pub use sheet::{Sheet, SheetColors, SheetMotion, SheetSide};
pub use shooting_stars::{MeteorShower, ShootingStars, SpaceBackground};
pub use sidebar::{
    Sidebar, SidebarChild, SidebarColors, SidebarItem, SidebarLook, SidebarMetrics, SidebarPart, SidebarRow,
    SidebarRows, SidebarSection, SidebarSelectors, SidebarTrigger, SidebarTriggerColors,
};
pub use sign_up::{SignUp, SignUpFormData};
pub use skeleton::{Skeleton, SkeletonAvatar, SkeletonReveal, SkeletonText};
pub use slide_pagination::SlidePagination;
pub use small_floating_dock::{
    SmallFloatingDock, SmallFloatingDockItem, SmallFloatingDockPosition, SmallFloatingDockSize,
    SmallFloatingDockVariant,
};
pub use smart_comparison::{ComparisonCategory, ComparisonFeature, ComparisonPlan, ComparisonValue, SmartComparison};
pub use smooth_accordion::{
    SmoothAccordion, SmoothAccordionColors, SmoothAccordionItem, SmoothAccordionMetrics, SmoothAccordionSelectors,
};
pub use sparkles_core::{SparkleCursorMode, SparkleDirection, SparkleShape, Sparkles, SparklesCore};
pub use speed_warp::SpeedWarp;
pub use split_button::{
    SplitButton, SplitButtonColors, SplitButtonMenuSide, SplitButtonMetrics, SplitButtonMotion, SplitButtonOption,
    SplitButtonSize, SplitButtonVariant,
};
pub use spotlight_card::{SpotlightCard, SpotlightCardColors, SpotlightCardMetrics};
pub use spotlight_search::{
    SpotlightSearch, SpotlightSearchBar, SpotlightSearchBarColors, SpotlightSearchBarMetrics, SpotlightSearchHeading,
    SpotlightSearchHeadingColors, SpotlightSearchHeadingMetrics, SpotlightSearchHighlight,
    SpotlightSearchHighlightColors, SpotlightSearchHighlightMetrics, SpotlightSearchItem, SpotlightSearchKeys,
    SpotlightSearchKeysColors, SpotlightSearchMark, SpotlightSearchRow, SpotlightSearchRowColors,
    SpotlightSearchRowMetrics, SpotlightSearchSpot,
};
pub use spring_select::{SpringSelect, SpringSelectOption};
pub use stack_unfold_panel::{StackUnfoldPanel, StackUnfoldVariant};
pub use stacked_cards::{StackedCard, StackedCards};
pub use stat_card::{GoodWhen, StatCard, StatCardColors, StatCardMetrics, StatCardMotion, StatGrid};
pub use status_dot::StatusDot;
pub use stepper::{Step, StepPanels, StepState, Stepper, StepperColors, StepperMetrics, StepperOrientation};
pub use sticky_note::{
    StickyNote, StickyNotePile, StickyNotePileEdge, StickyNotePileReach, StickyNoteSide, StickyNoteSwatch,
    StickyNoteTab, StickyNoteTone,
};
pub use sticky_pages::{StickyPage, StickyPageItem, StickyPages};
pub use story_card::{StoryCard, StoryCards};
pub use stretch_switch::{StretchSwitch, StretchSwitchColors, StretchSwitchMetrics, StretchSwitchMotion};
pub use tab_strip::{TabStrip, TabStripHandle, TabStripItem};
pub use text_input::{InputFrame, TextHistory, TextInput, TextInputEvent, TextMenu, TextMenuAction, text_menu};
pub use text_scramble_decoder::{ScrambleTrigger, TextScrambleDecoder};
pub use thinking_orb::{ThinkingOrb, ThinkingOrbState};
pub use torque_dial::TorqueDial;
pub use traffic_card::{TrafficCard, TrafficChannel, TrafficPoint, TrafficRange};
pub use typewriter_button::{TypewriterButton, TypewriterButtonVariant};
pub use undo_toast::{
    UndoToast, UndoToastColors, UndoToastMetrics, UndoToastMotion, UndoToastPosition, UndoToastVariant,
};
pub use unfold_accordion::{
    UnfoldAccordion, UnfoldAccordionColors, UnfoldAccordionItem, UnfoldAccordionMetrics, UnfoldAccordionVariant,
};
pub use velocity_toast::{VelocityToast, VelocityToastPosition, VelocityToastVariant};
pub use wallet_balance::{WalletAccount, WalletBalance};
pub use wallet_card::WalletCard;
pub use wave_slider::{WakeSlider, WaveSlider};
pub use wave_transition::{WavePalette, WaveSource, WaveTransition, WaveType};
pub use whiteboard::{BoardCard, BoardEditor, BoardEvent, BoardTool, CardStyle, Whiteboard};
