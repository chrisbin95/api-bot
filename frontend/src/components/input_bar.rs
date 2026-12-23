use crate::state::chat_engine::ChatEngine;
use api_bot_shared::MAX_PROMPT_CHARS;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

#[component]
pub fn InputBar(engine: ChatEngine) -> impl IntoView {
    let draft = RwSignal::new(String::new());
    let textarea_ref = NodeRef::<leptos::html::Textarea>::new();

    let is_streaming = engine.is_streaming;
    let is_switching = engine.is_switching;

    let adjust_height = move || {
        if let Some(el) = textarea_ref.get() {
            let html_el: &web_sys::HtmlElement = el.as_ref();
            let style = html_el.style();
            let _ = style.set_property("height", "auto");
            let scroll_h = el.scroll_height().clamp(44, 180);
            let _ = style.set_property("height", &format!("{scroll_h}px"));
        }
    };

    let engine_submit = engine.clone();
    let submit_draft = move || {
        let text = draft.get_untracked();
        let trimmed = text.trim();
        if trimmed.is_empty()
            || trimmed.chars().count() > MAX_PROMPT_CHARS
            || is_streaming.get_untracked()
            || is_switching.get_untracked()
        {
            return;
        }
        engine_submit.send_message(text);
        draft.set(String::new());
        if let Some(el) = textarea_ref.get() {
            let html_el: &web_sys::HtmlElement = el.as_ref();
            let _ = html_el.style().set_property("height", "44px");
        }
    };

    let submit_for_keydown = submit_draft.clone();
    let on_keydown = move |ev: web_sys::KeyboardEvent| {
        if ev.key() == "Enter" && !ev.shift_key() && !ev.is_composing() {
            ev.prevent_default();
            submit_for_keydown();
        }
    };

    let on_input = move |ev: web_sys::Event| {
        if let Some(target) = ev.target() {
            if let Ok(textarea) = target.dyn_into::<web_sys::HtmlTextAreaElement>() {
                draft.set(textarea.value());
                adjust_height();
            }
        }
    };

    let engine_stop = engine;

    view! {
        <footer class="safe-bottom flex-none border-t border-zinc-800/80 bg-[#09090b]/95 backdrop-blur-md px-3 sm:px-6 pt-2.5">
            <div class="max-w-3xl mx-auto w-full">
                <div class="flex items-end gap-2 rounded-2xl border border-zinc-700/80 bg-zinc-900/90 p-2 focus-within:border-indigo-500/80 focus-within:ring-1 focus-within:ring-indigo-500/40 transition-colors">
                    <textarea
                        node_ref=textarea_ref
                        rows="1"
                        placeholder=move || {
                            if is_switching.get() {
                                "Switching provider & transferring rolling context..."
                            } else {
                                "Message API BOT... (Enter to send, Shift+Enter for newline)"
                            }
                        }
                        disabled=move || is_switching.get()
                        prop:value=move || draft.get()
                        on:input=on_input
                        on:keydown=on_keydown
                        class="min-h-[44px] max-h-[180px] flex-1 resize-none bg-transparent px-2.5 py-2.5 text-sm sm:text-[15px] text-zinc-100 placeholder:text-zinc-500 focus:outline-none disabled:opacity-60"
                    ></textarea>

                    {move || {
                        if is_streaming.get() {
                            let stop_eng = engine_stop.clone();
                            view! {
                                <button
                                    type="button"
                                    aria-label="Stop Generating"
                                    class="min-h-[44px] min-w-[44px] shrink-0 inline-flex items-center justify-center rounded-xl bg-rose-600 hover:bg-rose-500 px-3.5 text-xs sm:text-sm font-semibold text-white transition-colors"
                                    on:click=move |_| stop_eng.stop_generating()
                                >
                                    "Stop"
                                </button>
                            }.into_any()
                        } else {
                            let send_fn = submit_draft.clone();
                            let over_limit = draft.get().chars().count() > MAX_PROMPT_CHARS;
                            let empty = draft.get().trim().is_empty();
                            view! {
                                <button
                                    type="button"
                                    aria-label="Send message"
                                    disabled=move || is_switching.get() || empty || over_limit
                                    class="min-h-[44px] min-w-[44px] shrink-0 inline-flex items-center justify-center rounded-xl bg-indigo-600 hover:bg-indigo-500 disabled:bg-zinc-800 disabled:text-zinc-500 px-4 text-xs sm:text-sm font-semibold text-white transition-colors"
                                    on:click=move |_| send_fn()
                                >
                                    "Send"
                                </button>
                            }.into_any()
                        }
                    }}
                </div>

                <div class="mt-1.5 flex items-center justify-between px-1 text-[11px] text-zinc-500">
                    <span>"Strict payload isolation: max 2 turns + 800-char summary"</span>
                    <span class=move || {
                        let len = draft.get().chars().count();
                        if len > MAX_PROMPT_CHARS {
                            "text-rose-400 font-semibold"
                        } else if len > 3_500 {
                            "text-amber-400"
                        } else {
                            "text-zinc-500"
                        }
                    }>
                        {move || format!("{}/{MAX_PROMPT_CHARS}", draft.get().chars().count())}
                    </span>
                </div>
            </div>
        </footer>
    }
}
