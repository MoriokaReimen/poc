//! Every text on the screen, in each language.

use ratatui::layout::Size;

use crate::Language;

/// The screen texts of one language.
///
/// There is one constant of this type per language, so a missing translation does not compile.
/// A text with values is a function.
pub(crate) struct Texts {
    pub(crate) podcasts: &'static str,
    pub(crate) my_lists: &'static str,
    pub(crate) youtube_music: &'static str,
    pub(crate) downloads: &'static str,
    pub(crate) no_podcasts: &'static str,
    pub(crate) no_lists: &'static str,
    pub(crate) no_tracks: &'static str,
    pub(crate) no_downloads: &'static str,
    pub(crate) player: &'static str,
    pub(crate) nothing_is_playing: &'static str,
    /// The whole status line, with the space at its start.
    pub(crate) key_hints: &'static str,
    pub(crate) help: &'static str,
    pub(crate) go_to_tab: &'static str,
    pub(crate) next_tab: &'static str,
    pub(crate) toggle_help: &'static str,
    pub(crate) close: &'static str,
    pub(crate) quit: &'static str,
    /// Takes the size of the terminal and the smallest supported size.
    pub(crate) too_small: fn(Size, Size) -> String,
}

const EN: Texts = Texts {
    podcasts: "Podcasts",
    my_lists: "My Lists",
    youtube_music: "YouTube Music",
    downloads: "Downloads",
    no_podcasts: "No podcasts yet",
    no_lists: "No lists yet",
    no_tracks: "No tracks yet",
    no_downloads: "No downloads yet",
    player: "Player",
    nothing_is_playing: "Nothing is playing",
    key_hints: " ? Help  q Quit",
    help: "Help",
    go_to_tab: "Go to tab",
    next_tab: "Next tab",
    toggle_help: "Open or close help",
    close: "Close",
    quit: "Quit",
    too_small: |size, min| format!("Terminal too small: {size} (need {min})"),
};

const JA: Texts = Texts {
    podcasts: "ポッドキャスト",
    my_lists: "マイリスト",
    youtube_music: "YouTube Music",
    downloads: "ダウンロード",
    no_podcasts: "ポッドキャストはまだありません",
    no_lists: "リストはまだありません",
    no_tracks: "曲はまだありません",
    no_downloads: "ダウンロードはまだありません",
    player: "プレーヤー",
    nothing_is_playing: "再生していません",
    key_hints: " ? ヘルプ  q 終了",
    help: "ヘルプ",
    go_to_tab: "タブへ移動",
    next_tab: "次のタブ",
    toggle_help: "ヘルプを開く・閉じる",
    close: "閉じる",
    quit: "終了",
    too_small: |size, min| format!("端末が小さすぎます: {size} ({min} が必要)"),
};

const ZH_CN: Texts = Texts {
    podcasts: "播客",
    my_lists: "我的列表",
    youtube_music: "YouTube Music",
    downloads: "下载",
    no_podcasts: "还没有播客",
    no_lists: "还没有列表",
    no_tracks: "还没有曲目",
    no_downloads: "还没有下载",
    player: "播放器",
    nothing_is_playing: "未在播放",
    key_hints: " ? 帮助  q 退出",
    help: "帮助",
    go_to_tab: "转到标签页",
    next_tab: "下一个标签页",
    toggle_help: "打开或关闭帮助",
    close: "关闭",
    quit: "退出",
    too_small: |size, min| format!("终端太小: {size} (需要 {min})"),
};

impl Language {
    /// The screen texts of this language. [`Language::Auto`] gives the English ones.
    pub(crate) fn texts(self) -> &'static Texts {
        match self {
            Self::Auto | Self::En => &EN,
            Self::Ja => &JA,
            Self::ZhCn => &ZH_CN,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_1_each_language_has_its_own_texts() {
        assert_eq!(Language::En.texts().quit, "Quit");
        assert_eq!(Language::Ja.texts().quit, "終了");
        assert_eq!(Language::ZhCn.texts().quit, "退出");
    }

    #[test]
    fn fr_2_auto_that_is_not_resolved_is_english() {
        assert_eq!(Language::Auto.texts().quit, "Quit");
    }

    #[test]
    fn fr_3_size_message_has_both_sizes() {
        let message =
            |language: Language| (language.texts().too_small)(Size::new(7, 123), Size::new(80, 24));
        assert_eq!(
            message(Language::En),
            "Terminal too small: 7x123 (need 80x24)"
        );
        assert_eq!(
            message(Language::Ja),
            "端末が小さすぎます: 7x123 (80x24 が必要)"
        );
        assert_eq!(message(Language::ZhCn), "终端太小: 7x123 (需要 80x24)");
    }
}
