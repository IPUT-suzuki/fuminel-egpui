use web_time::{Duration, SystemTime, UNIX_EPOCH};

use egpui::{Chat, ChatAttachment, ChatConversationThread, ChatMessageItem, MessageRole, MessageStatus};
use gpui::{AnyView, App, Context, Entity, SharedString, Task, Window, div, prelude::*, px};

const REPLY: &str = "Certainly! EasyUI provides a fully compound `<DataTable>` component with sorting, searching, selection, and responsive pagination:

```tsx
<DataTable data={users} columns={columns}>
  <DataTableToolbar title=\"Team Directory\" />
  <DataTableFilters />
  <DataTableContent />
  <DataTablePagination />
</DataTable>
```

It adheres to strict monochromatic styling and supports full keyboard navigation out of the box.";

/// `INITIAL_CHAT_MESSAGES`.
fn initial_messages() -> Vec<ChatMessageItem> {
    vec![
        ChatMessageItem::new(
            "msg-1",
            MessageRole::User,
            "Can you show me how to compose an accessible data table in EasyUI?",
        )
        .author("Alex")
        .timestamp("10:41 AM")
        .status(MessageStatus::Delivered),
        ChatMessageItem::new("msg-2", MessageRole::Assistant, REPLY)
            .author("EasyAI Assistant")
            .timestamp("10:42 AM")
            .status(MessageStatus::Delivered),
    ]
}

/// `INITIAL_THREADS`.
fn initial_threads() -> Vec<ChatConversationThread> {
    vec![
        ChatConversationThread::new("t-1", "Data Table Architecture", "10:40 AM").group("Today"),
        ChatConversationThread::new("t-2", "Framer Motion Spring Tokens", "Yesterday").group("Yesterday"),
        ChatConversationThread::new("t-3", "Accessibility (WCAG) Audit", "2 days ago").group("Previous"),
    ]
}

fn now() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis())
}

pub fn build(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<ChatPage>| {
        let page = cx.entity().downgrade();
        let (send, select, new_chat, clear) = (page.clone(), page.clone(), page.clone(), page);
        let chat = cx.new(|cx| {
            Chat::new(window, cx)
                .with_messages(initial_messages())
                .threads(initial_threads())
                .active_thread_id("t-1")
                .on_send_message(move |text, attachments, window, cx| {
                    send.update(cx, |page, cx| page.send(text, attachments, window, cx))
                        .ok();
                })
                .on_select_thread(move |id, _, cx| {
                    let id = id.clone();
                    select
                        .update(cx, |page, cx| {
                            page.chat.update(cx, |chat, cx| chat.set_active_thread_id(id, cx));
                        })
                        .ok();
                })
                .on_new_chat(move |_, cx| {
                    new_chat.update(cx, |page, cx| page.new_chat(cx)).ok();
                })
                .on_clear_chat(move |_, cx| {
                    clear
                        .update(cx, |page, cx| {
                            page.chat.update(cx, |chat, cx| chat.set_messages([], cx));
                        })
                        .ok();
                })
        });
        ChatPage {
            chat,
            threads: initial_threads(),
            reply: None,
        }
    })
    .into()
}

/// The page's demo (`ChatLiveShowcase`): a reply comes 1.2s after each message.
struct ChatPage {
    chat: Entity<Chat>,
    threads: Vec<ChatConversationThread>,
    reply: Option<Task<()>>,
}

impl ChatPage {
    /// `handleSendMessage`.
    fn send(&mut self, text: &str, attachments: &[ChatAttachment], window: &mut Window, cx: &mut Context<Self>) {
        let user = ChatMessageItem::new(format!("msg-{}", now()), MessageRole::User, text.to_owned())
            .author("You")
            .timestamp("Just now")
            .status(MessageStatus::Sent)
            .attachments(attachments.iter().cloned());
        self.chat.update(cx, |chat, cx| {
            let mut messages = chat.messages().to_vec();
            messages.push(user);
            chat.set_messages(messages, cx);
            chat.set_generating(true, cx);
        });
        // `text.slice(0, 40)`, counted in UTF-16 units.
        let mut units = 0;
        let head: String = text
            .chars()
            .take_while(|ch| {
                units += ch.len_utf16();
                units <= 40
            })
            .collect();
        let more = if text.encode_utf16().count() > 40 { "..." } else { "" };
        let content: SharedString = format!(
            "Acknowledged! I received your instruction regarding: \"{head}{more}\". The EasyUI component library has synchronized these updates with zero breaking changes."
        )
        .into();
        self.reply = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1200)).await;
            this.update(cx, |page, cx| {
                let bot = ChatMessageItem::new(format!("msg-{}", now() + 1), MessageRole::Assistant, content)
                    .author("EasyAI Assistant")
                    .timestamp("Just now")
                    .status(MessageStatus::Delivered);
                page.chat.update(cx, |chat, cx| {
                    let mut messages = chat.messages().to_vec();
                    messages.push(bot);
                    chat.set_messages(messages, cx);
                    chat.set_generating(false, cx);
                });
            })
            .ok();
        }));
    }

    /// `handleNewChat`.
    fn new_chat(&mut self, cx: &mut Context<Self>) {
        let id = format!("t-{}", now());
        self.threads.insert(
            0,
            ChatConversationThread::new(id.clone(), "New Conversation", "Just now").group("Today"),
        );
        let threads = self.threads.clone();
        self.chat.update(cx, |chat, cx| {
            chat.set_threads(threads, cx);
            chat.set_active_thread_id(id, cx);
            chat.set_messages(
                [ChatMessageItem::new(
                    format!("welcome-{}", now()),
                    MessageRole::Assistant,
                    "Hello! I am your EasyUI assistant. How can I assist you with your component design today?",
                )
                .timestamp("Just now")],
                cx,
            );
        });
    }
}

impl Render for ChatPage {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let sm = f32::from(window.viewport_size().width) >= 640.;
        div().flex().justify_center().child(
            div()
                .w_full()
                .max_w(px(896.))
                .py(px(if sm { 0. } else { 4. }))
                .child(self.chat.clone()),
        )
    }
}
