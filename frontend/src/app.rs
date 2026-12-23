use crate::components::chat_list::ChatList;
use crate::components::header::Header;
use crate::components::input_bar::InputBar;
use crate::components::settings_modal::SettingsModal;
use crate::components::sidebar::Sidebar;
use crate::state::chat_engine::ChatEngine;
use leptos::prelude::*;

#[component]
pub fn App() -> impl IntoView {
    let engine = ChatEngine::new();

    view! {
        <div class="app-shell flex flex-col w-full bg-[#09090b] text-zinc-100 overflow-hidden">
            <Header engine=engine.clone() />
            <div class="flex flex-1 min-h-0 overflow-hidden">
                <Sidebar engine=engine.clone() />
                <div class="flex-1 flex flex-col min-w-0 overflow-hidden">
                    <ChatList engine=engine.clone() />
                    <InputBar engine=engine.clone() />
                </div>
            </div>
            <SettingsModal engine=engine />
        </div>
    }
}
