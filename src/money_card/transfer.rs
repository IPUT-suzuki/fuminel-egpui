//! The contents of Money Card's sheets: `TransferSheet` (send and receive, with its keypad and its success screen),
//! `ActivityList`, and the settings with their `Switch` and `CopyLink`.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, Context, ElementId, Entity, FontWeight, IntoElement, KeyDownEvent, ParentElement, SharedString, Styled,
    Subscription, Window, div, prelude::*, px,
};

use crate::motion::{self, Transition, Tween};
use crate::overlay::child_id;
use crate::pointer::Pointer;
use crate::pressable::{self};
use crate::tailwind::TailwindShadow;
use crate::tailwind::{
    BLUE_500, EMERALD_50, EMERALD_600, NEUTRAL_50, NEUTRAL_100, NEUTRAL_200, NEUTRAL_300, NEUTRAL_400, NEUTRAL_500,
    NEUTRAL_600, NEUTRAL_900, RED_600,
};
use crate::text_input::{InputFrame, TextInput, TextInputEvent};
use crate::theme::ActiveTheme;

use super::art::{BACK, COPY, check_mark, face, ico, ico_scaled, spinner, tx_icon};
use super::format::{self, cents, js_length, press, show_raw};
use super::{
    EASE_OUT, FULL, MoneyCard, SheetConfig, TransferRequest, blue_ring, button_focus, focus_marks, hex, pressed_scale,
};
use crate::motion::Spring;
use {crate::tailwind::TailwindText, crate::text::TrackedText, crate::truncate::TruncatedText};

/// The state of `TransferSheet`.
pub(super) struct Transfer {
    contact_id: Option<SharedString>,
    raw: String,
    note: Entity<TextInput>,
    pub(super) pending: bool,
    error: Option<SharedString>,
    /// The amount and the name of a transfer done.
    done: Option<(f64, SharedString)>,
    _subscription: Subscription,
}

impl Transfer {
    pub(super) fn new(contact_id: Option<SharedString>, window: &mut Window, cx: &mut Context<MoneyCard>) -> Self {
        // Tab goes on to the sheet's, which keeps the focus in the sheet and shows the next stop's outline.
        let note = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder("Add a note")
                .max_length(40)
                .placeholder_color(hex(NEUTRAL_400))
                .tab_navigation(false)
        });
        let subscription = cx.subscribe_in(&note, window, |this, _, event: &TextInputEvent, window, cx| {
            let waiting = this
                .transfer
                .as_ref()
                .is_none_or(|transfer| transfer.pending || transfer.done.is_some());
            if *event == TextInputEvent::Enter && !waiting {
                this.submit(window, cx);
            }
        });
        Self {
            contact_id,
            raw: String::new(),
            note,
            pending: false,
            error: None,
            done: None,
            _subscription: subscription,
        }
    }
}

/// What the transfer comes to: its cents, whether it is more than the balance, and whether it may be submitted.
struct Totals {
    cents: i64,
    over: bool,
    valid: bool,
}

impl MoneyCard {
    fn sending(&self) -> bool {
        matches!(self.sheet, Some(SheetConfig::Send(_)))
    }

    fn totals(&self) -> Option<Totals> {
        let transfer = self.transfer.as_ref()?;
        let cents = cents(&transfer.raw);
        let over = self.sending() && cents > (self.balance * 100.).round() as i64;
        let contact = self
            .contacts
            .iter()
            .any(|contact| Some(&contact.id) == transfer.contact_id.as_ref());
        Some(Totals {
            cents,
            over,
            valid: contact && cents > 0 && !over,
        })
    }

    /// `submit`: runs `onSend` or `onRequest`, then shows the success screen or the error.
    pub(super) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Totals { cents, valid, .. }) = self.totals() else {
            return;
        };
        let send = self.sending();
        let handler = if send {
            self.on_send.clone()
        } else {
            self.on_request.clone()
        };
        let Some(transfer) = self.transfer.as_mut() else {
            return;
        };
        let contact = self
            .contacts
            .iter()
            .find(|contact| Some(&contact.id) == transfer.contact_id.as_ref())
            .cloned();
        let Some(contact) = contact.filter(|_| valid && !transfer.pending) else {
            return;
        };
        transfer.pending = true;
        transfer.error = None;
        let request = TransferRequest {
            contact,
            amount: cents as f64 / 100.,
            note: transfer.note.read(cx).value().trim().to_owned(),
        };
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = match handler {
                // The handler runs once this card is no longer being updated, so that it may update it.
                Some(handler) => match cx.update(|window, cx| handler(&request, window, cx)) {
                    Ok(task) => task.await,
                    Err(_) => return,
                },
                None => {
                    cx.background_executor().timer(Duration::from_millis(600)).await;
                    Ok(())
                }
            };
            this.update(cx, |this, cx| {
                if let Some(transfer) = this.transfer.as_mut() {
                    match result {
                        Ok(()) => transfer.done = Some((request.amount, request.contact.name.clone())),
                        Err(message) => {
                            transfer.error = Some(if message.is_empty() {
                                "Something went wrong. Please try again.".into()
                            } else {
                                message
                            })
                        }
                    }
                    transfer.pending = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// `TransferSheet`'s `onKeyDown`: digits, `.` and `,` type the amount, Backspace deletes, Enter submits.
    /// Enter on a button presses the button (GPUI clicks it), and in the note field submits through its event.
    pub(super) fn transfer_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(transfer) = self.transfer.as_mut() else {
            return;
        };
        if !matches!(self.sheet, Some(SheetConfig::Send(_) | SheetConfig::Request))
            || transfer.pending
            || transfer.done.is_some()
            // The note field takes its own keys; its Enter submits through its event.
            || transfer.note.read(cx).is_focused(window)
        {
            return;
        }
        let keystroke = &event.keystroke;
        if keystroke.modifiers.platform || keystroke.modifiers.control || keystroke.modifiers.alt {
            return;
        }
        match keystroke.key.as_str() {
            "backspace" => {
                transfer.raw = press(&transfer.raw, "⌫");
                cx.stop_propagation();
                cx.notify();
            }
            _ => {
                let Some(typed) = keystroke.key_char.as_deref() else {
                    return;
                };
                if matches!(
                    typed,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "." | ","
                ) {
                    transfer.error = None;
                    transfer.raw = press(&transfer.raw, if typed == "," { "." } else { typed });
                    cx.stop_propagation();
                    cx.notify();
                }
            }
        }
    }

    fn press_key(&mut self, key: &'static str, cx: &mut Context<Self>) {
        if let Some(transfer) = self.transfer.as_mut() {
            transfer.error = None;
            transfer.raw = press(&transfer.raw, key);
            cx.notify();
        }
    }

    /// A rounded `<button>` that shrinks to `scale` as it is pressed: a tab stop unless `disabled`. Gives it, its
    /// scale, and whether a key moved the focus to it.
    fn pill(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        id: ElementId,
        scale: f32,
        seconds: f32,
        disabled: bool,
    ) -> (gpui::Stateful<gpui::Div>, f32, bool) {
        let (pointer, value, _) = pressed_scale(window, cx, &id, scale, Tween::tailwind(seconds));
        let (focus, focus_shown) = button_focus(window, cx, &id);
        let button = pointer.track(div().id(id)).relative();
        if disabled {
            (button, value, false)
        } else {
            (button.track_focus(&focus), value, focus_shown)
        }
    }

    pub(super) fn transfer_view(
        &mut self,
        config: &SheetConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let base = self.key(cx, "transfer");
        let send = matches!(config, SheetConfig::Send(_));
        let Some(totals) = self.totals() else {
            return div().into_any_element();
        };
        let Some(transfer) = self.transfer.as_ref() else {
            return div().into_any_element();
        };
        if let Some((amount, name)) = transfer.done.clone() {
            return self.done_view(send, amount, &name, &base, window, cx);
        }
        let contact_id = transfer.contact_id.clone();
        let raw = transfer.raw.clone();
        let pending = transfer.pending;
        let error = transfer.error.clone();
        let note = transfer.note.clone();
        let contact = self
            .contacts
            .iter()
            .find(|contact| Some(&contact.id) == contact_id.as_ref())
            .cloned();

        // The contacts.
        let mut people = Vec::new();
        let contacts: Vec<_> = self
            .contacts
            .iter()
            .take(super::MAX_VISIBLE_CONTACTS)
            .cloned()
            .collect();
        for person in contacts {
            let id = ElementId::NamedChild(Arc::new(child_id(&base, "contact")), person.id.clone());
            let on = contact_id.as_ref() == Some(&person.id);
            let opacity = motion::animate(
                window,
                cx,
                child_id(&id, "opacity"),
                if on || contact_id.is_none() { 1. } else { 0.55 },
                Tween::tailwind(0.2),
            );
            let ring = motion::animate(
                window,
                cx,
                child_id(&id, "ring"),
                if on { 1. } else { 0. },
                Tween::tailwind(0.2),
            );
            let (button, scale, focus_shown) = self.pill(window, cx, id, 0.95, 0.15, false);
            let person_id = person.id.clone();
            let size = 52. * scale;
            people.push(
                button
                    .w(px(60.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1p5()
                    .py_1()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(transfer) = this.transfer.as_mut() {
                            transfer.contact_id = Some(person_id.clone());
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .relative()
                            .size(px(52.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(opacity)
                            .child(
                                div()
                                    .size(px(size))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .overflow_hidden()
                                    .rounded_full()
                                    .bg(person.tint)
                                    .text_size(px(26. * scale))
                                    .child(face(&person.avatar, size, window, cx)),
                            )
                            .when(ring > 0., |avatar| {
                                avatar.child(crate::focus::outline(px(26.), 2., 2., hex(NEUTRAL_900).opacity(ring)))
                            }),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_size(px(12. * scale))
                            .line_height(px(18. * scale))
                            .when(on, |name| name.font_weight(FontWeight::MEDIUM))
                            .text_color(hex(if on { NEUTRAL_900 } else { NEUTRAL_500 }))
                            .child(TruncatedText::new(person.name.clone())),
                    )
                    .when(focus_shown, |button| {
                        button.children(focus_marks(25.2, Some(blue_ring()), false, cx))
                    }),
            );
        }

        // The amount.
        let shown = show_raw(&raw, &self.money);
        let size = match js_length(&shown) {
            length if length > 11 => 34.,
            length if length > 8 => 44.,
            _ => 56.,
        };
        let subtitle = if totals.over {
            "That's more than your balance".to_owned()
        } else if send {
            format!("Balance {}", self.money.full(self.balance))
        } else if let Some(contact) = &contact {
            format!("Requesting from {}", contact.name)
        } else {
            "Choose who to request from".to_owned()
        };

        // The note.
        let focused = note.read(cx).is_focused(window);
        let note_ring = motion::animate(
            window,
            cx,
            child_id(&base, "note-ring"),
            if focused { 1. } else { 0. },
            Tween::tailwind(0.15),
        );
        let note_field = {
            div()
                .relative()
                .h_11()
                .w_full()
                .flex()
                .items_center()
                .rounded(px(25.2))
                .bg(hex(NEUTRAL_100))
                .px_4()
                .text_size(px(16.))
                .line_height(px(24.))
                .text_color(hex(NEUTRAL_900))
                .input_frame(&note, cx)
                .child(div().flex_1().min_w_0().child(note.clone()))
                // `focus:ring-2 focus:ring-blue-500/50` (`transition-shadow`), and the page's outline, which a field
                // shows whenever it has the focus.
                .when(note_ring > 0., |field| {
                    field.child(crate::focus::outline(
                        px(25.2),
                        2.,
                        0.,
                        hex(BLUE_500).opacity(0.5 * note_ring),
                    ))
                })
                .when(focused, |field| {
                    field.child(crate::focus::focus_visible(px(25.2), cx.theme().indicator_active))
                })
        };

        // The keypad.
        let keys: [&'static str; 12] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", ".", "0", "⌫"];
        let mut rows = Vec::new();
        for row in keys.chunks(3) {
            let mut buttons = Vec::new();
            for &key in row {
                let id = ElementId::NamedChild(Arc::new(child_id(&base, "key")), key.into());
                let pointer = Pointer::of(window, cx, &id);
                let pressed = pointer.pressed;
                let (button, scale, focus_shown) = self.pill(window, cx, id, 0.95, 0.1, false);
                let active = motion::animate(
                    window,
                    cx,
                    child_id(&base, key_name(key)),
                    if pressed { 1. } else { 0. },
                    Tween::tailwind(0.1),
                );
                let label = if key == "⌫" {
                    ico_scaled(BACK, px(24.), 1.8, hex(NEUTRAL_900), scale).into_any_element()
                } else {
                    div()
                        .relative()
                        .text_size(px(22. * scale))
                        .line_height(px(33. * scale))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(hex(NEUTRAL_900))
                        .child(key)
                        .tw_tabular_nums()
                        .into_any_element()
                };
                buttons.push(
                    button
                        .flex_1()
                        .h(px(50.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| this.press_key(key, cx)))
                        .child(pressable::scaled(scale).rounded(px(25.2)).bg(motion::mix_css(
                            hex(NEUTRAL_100),
                            hex(NEUTRAL_200),
                            active,
                        )))
                        .child(label)
                        .when(focus_shown, |button| {
                            button.children(focus_marks(25.2, Some(blue_ring()), false, cx))
                        }),
                );
            }
            rows.push(div().flex().gap_2().children(buttons));
        }

        // The submit button.
        let enabled = totals.valid && !pending;
        let label = if pending {
            if send { "Sending…" } else { "Requesting…" }.to_owned()
        } else if let Some(contact) = contact.as_ref() {
            if totals.cents == 0 {
                "Enter an amount".to_owned()
            } else if totals.over {
                "Not enough balance".to_owned()
            } else {
                format!(
                    "{} {} {} {}",
                    if send { "Send" } else { "Request" },
                    self.money.full(totals.cents as f64 / 100.),
                    if send { "to" } else { "from" },
                    contact.name
                )
            }
        } else {
            "Choose a recipient".to_owned()
        };
        let colors = motion::animate(
            window,
            cx,
            child_id(&base, "submit-colors"),
            if enabled { 1. } else { 0. },
            Tween::tailwind(0.15),
        );
        // `disabled={!valid || status === "pending"}`: out of the tab order then.
        let (submit, scale, submit_focus_shown) = self.pill(
            window,
            cx,
            child_id(&base, "submit"),
            if enabled { 0.98 } else { 1. },
            0.15,
            !enabled,
        );
        let text = motion::mix_css(hex(NEUTRAL_400), gpui::white(), colors);
        let submit = submit
            .h(px(56.))
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .when(enabled, |submit| {
                submit
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
            })
            .child(pressable::scaled(scale).rounded_full().bg(motion::mix_css(
                hex(NEUTRAL_200),
                hex(NEUTRAL_900),
                colors,
            )))
            .when(pending, |submit| {
                submit.child(div().relative().child(spinner(child_id(&base, "spinner"), text)))
            })
            .child(
                div()
                    .relative()
                    .min_w_0()
                    .px_2()
                    .truncate()
                    .text_size(px(17. * scale))
                    .line_height(px(25.5 * scale))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(text)
                    .child(TruncatedText::new(label)),
            )
            .when(submit_focus_shown, |submit| {
                submit.children(focus_marks(FULL, Some(blue_ring()), true, cx))
            });

        let copy = (!send)
            .then(|| self.payment_link.clone())
            .flatten()
            .map(|_| self.copy_link_button("request", false, window, cx));

        div()
            // The keys type the amount while the focus is on the view's buttons, as EasyUI's `onKeyDown` there.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.transfer_key(event, window, cx)))
            .flex()
            .flex_col()
            .gap(px(14.))
            .pt_1()
            .child(div().flex().justify_between().gap_1().children(people))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_2()
                            .text_size(px(size))
                            .line_height(px(size * 1.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                div()
                                    .text_color(hex(NEUTRAL_300))
                                    .child(TrackedText::new(self.money.symbol.clone(), -0.03)),
                            )
                            .child(
                                div()
                                    .text_color(hex(if raw.is_empty() { NEUTRAL_300 } else { NEUTRAL_900 }))
                                    .child(TrackedText::new(shown.clone(), -0.03)),
                            )
                            .tw_tabular_nums(),
                    )
                    .child(
                        div()
                            .mt_1()
                            .h_5()
                            .text_size(px(13.))
                            .line_height(px(19.5))
                            .text_color(hex(if totals.over { RED_600 } else { NEUTRAL_400 }))
                            .child(subtitle),
                    ),
            )
            .child(note_field)
            .child(div().flex().flex_col().gap_2().children(rows))
            .child(div().min_h_5().flex().justify_center().children(error.map(|error| {
                div()
                    .text_center()
                    .text_size(px(13.))
                    .line_height(px(19.5))
                    .text_color(hex(RED_600))
                    .child(error)
            })))
            .child(submit)
            .children(copy.map(|copy| div().flex().justify_center().child(copy)))
            .into_any_element()
    }

    /// The success screen of a transfer: a circle that pops, a check drawn in it, and "Done".
    fn done_view(
        &mut self,
        send: bool,
        amount: f64,
        name: &SharedString,
        base: &ElementId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pop = motion::animate_from(
            window,
            cx,
            child_id(base, "done-pop"),
            0.,
            1.,
            Spring::from_duration(0.5, 0.3),
        );
        let line = motion::animate_from(
            window,
            cx,
            child_id(base, "done-check"),
            0.,
            1.,
            Transition::from(Tween::new(0.4, EASE_OUT)).delay(0.15),
        );
        let scale = motion::lerp(0.6, 1., pop);
        let (done, press, done_focus_shown) = self.pill(window, cx, child_id(base, "done"), 0.98, 0.15, false);
        let text = if send {
            format!("{} to {name}", self.money.full(amount))
        } else {
            format!("{name} was asked for {}", self.money.full(amount))
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .px_2()
            .pb_2()
            .pt_6()
            .text_center()
            .child(
                div()
                    .relative()
                    .size_20()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(pop.clamp(0., 1.))
                    .child(pressable::scaled(scale).rounded_full().bg(hex(EMERALD_50)))
                    .child(div().relative().child(check_mark(hex(EMERALD_600), line, scale))),
            )
            .child(
                div()
                    .mt_5()
                    .text_size(px(22.))
                    .line_height(px(33.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(hex(NEUTRAL_900))
                    .flex()
                    .child(TrackedText::new(
                        if send { "Money sent" } else { "Request sent" },
                        -0.02,
                    )),
            )
            .child(
                div()
                    .mt_1()
                    .text_size(px(15.))
                    .line_height(px(22.5))
                    .text_color(hex(NEUTRAL_500))
                    .child(text),
            )
            .child(
                done.mt_7()
                    .h(px(56.))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
                    .child(pressable::scaled(press).rounded_full().bg(hex(NEUTRAL_900)))
                    .child(
                        div()
                            .relative()
                            .text_size(px(17. * press))
                            .line_height(px(25.5 * press))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(gpui::white())
                            .child("Done"),
                    )
                    .when(done_focus_shown, |done| {
                        done.children(focus_marks(FULL, Some(blue_ring()), true, cx))
                    }),
            )
            .into_any_element()
    }

    /// `ActivityList`.
    pub(super) fn activity_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.transactions.is_empty() {
            return div()
                .py_10()
                .text_center()
                .text_size(px(15.))
                .line_height(px(22.5))
                .text_color(hex(NEUTRAL_400))
                .child("No transactions yet")
                .into_any_element();
        }
        let count = self.transactions.len();
        let transactions = self.transactions.clone();
        let items: Vec<_> = transactions
            .iter()
            .enumerate()
            .map(|(index, transaction)| {
                let incoming = transaction.amount > 0.;
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_3()
                    .when(index + 1 < count, |item| {
                        item.border_b_1().border_color(hex(NEUTRAL_100))
                    })
                    .child(div().flex_none().size_11().child(tx_icon(
                        transaction.icon.as_ref(),
                        transaction.amount,
                        44.,
                        22.,
                        window,
                        cx,
                    )))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(15.))
                                    .line_height(px(22.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(TruncatedText::new(transaction.title.clone())),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(19.5))
                                    .text_color(hex(NEUTRAL_400))
                                    .child(format::format_date(transaction.date, &self.locale)),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(16.))
                            .line_height(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(hex(if incoming { EMERALD_600 } else { NEUTRAL_900 }))
                            .child(format!(
                                "{}{}",
                                if incoming { "+" } else { "" },
                                self.money.full(transaction.amount.abs())
                            ))
                            .tw_tabular_nums(),
                    )
            })
            .collect();
        div().flex().flex_col().pt_1().children(items).into_any_element()
    }

    /// The settings: hiding the balance, and the payment link.
    pub(super) fn settings_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let base = self.key(cx, "settings");
        let hidden = self.hidden;
        let knob = motion::animate(
            window,
            cx,
            child_id(&base, "knob"),
            if hidden { 20. } else { 0. },
            Spring::from_duration(0.3, 0.15),
        );
        let track = motion::animate(
            window,
            cx,
            child_id(&base, "track"),
            if hidden { 1. } else { 0. },
            Tween::tailwind(0.2),
        );
        // `role="switch"` on a `<button>`: Enter and Space flip it.
        let switch_id = child_id(&base, "switch");
        let (switch_focus, switch_focus_shown) = button_focus(window, cx, &switch_id);
        let switch = div()
            .id(switch_id)
            .track_focus(&switch_focus)
            .relative()
            .flex_none()
            .h_8()
            .w(px(52.))
            .rounded_full()
            .bg(motion::mix_css(hex(NEUTRAL_200), hex(NEUTRAL_900), track))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.hidden = !this.hidden;
                cx.notify();
            }))
            .child(
                div()
                    .absolute()
                    .left(px(4. + knob))
                    .top_1()
                    .size_6()
                    .rounded_full()
                    .bg(gpui::white())
                    .tw_shadow_sm(),
            )
            .when(switch_focus_shown, |switch| {
                switch.children(focus_marks(FULL, Some(blue_ring()), true, cx))
            });
        let title = |text: &'static str| {
            div()
                .text_size(px(15.))
                .line_height(px(22.5))
                .font_weight(FontWeight::MEDIUM)
                .child(text)
        };
        let note = |text: &'static str| {
            div()
                .text_size(px(13.))
                .line_height(px(19.5))
                .text_color(hex(NEUTRAL_500))
                .child(text)
        };
        let link = self.payment_link.clone().map(|_| {
            div()
                .rounded(px(25.2))
                .bg(hex(NEUTRAL_50))
                .p_4()
                .child(title("Your payment link"))
                .child(note("Anyone with this link can pay you").mb_1())
                .child(self.copy_link_button("settings", true, window, cx))
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .rounded(px(25.2))
                    .bg(hex(NEUTRAL_50))
                    .p_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(title("Hide balance"))
                            .child(note("Mask your balance on the card")),
                    )
                    .child(switch),
            )
            .children(link)
            .into_any_element()
    }

    /// `CopyLink`: the payment link, which a press copies; "Link copied" for 1.6 seconds after.
    fn copy_link_button(
        &mut self,
        which: &'static str,
        pull_left: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = ElementId::NamedChild(Arc::new(self.key(cx, "copy-link")), which.into());
        let (pointer, scale, hovered) = pressed_scale(window, cx, &id, 0.97, Tween::tailwind(0.15));
        let (focus, focus_shown) = button_focus(window, cx, &id);
        let hover = motion::animate(
            window,
            cx,
            child_id(&id, "hover"),
            if hovered { 1. } else { 0. },
            Tween::tailwind(0.15),
        );
        let copied = self.copied.contains(&which);
        let link = self.payment_link.clone().unwrap_or_default();
        div()
            .flex()
            .when(pull_left, |row| row.ml(px(-16.)))
            .child(
                pointer
                    .track(div().id(id))
                    .track_focus(&focus)
                    .relative()
                    .h_11()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .px_4()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.copy_link(which, cx)))
                    .child(
                        pressable::scaled(scale)
                            .rounded_full()
                            .bg(hex(NEUTRAL_100).opacity(hover)),
                    )
                    .child(
                        div()
                            .relative()
                            .child(ico(COPY, px(16. * scale), 1.8, hex(NEUTRAL_600))),
                    )
                    .child(
                        div()
                            .relative()
                            .text_size(px(14. * scale))
                            .line_height(px(21. * scale))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(hex(NEUTRAL_600))
                            .child(if copied { "Link copied".into() } else { link }),
                    )
                    .when(focus_shown, |button| {
                        button.children(focus_marks(FULL, Some(blue_ring()), false, cx))
                    }),
            )
            .into_any_element()
    }
}

/// The name of a key's state.
fn key_name(key: &str) -> &'static str {
    match key {
        "1" => "key-1",
        "2" => "key-2",
        "3" => "key-3",
        "4" => "key-4",
        "5" => "key-5",
        "6" => "key-6",
        "7" => "key-7",
        "8" => "key-8",
        "9" => "key-9",
        "0" => "key-0",
        "." => "key-dot",
        _ => "key-back",
    }
}
