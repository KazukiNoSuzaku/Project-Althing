//! Word lists and a tiny sentence generator for seeded posts.

use rand::{Rng, rngs::StdRng, seq::SliceRandom};

pub const FIRST_NAMES: &[&str] = &[
    "Ada", "Alan", "Amara", "Anika", "Ari", "Ben", "Bea", "Carla", "Chen", "Dara", "Diego", "Elif",
    "Emil", "Esme", "Farah", "Felix", "Grace", "Hana", "Hugo", "Ines", "Ivan", "Jada", "Jonas",
    "Kai", "Kemi", "Lars", "Lea", "Leon", "Lina", "Luca", "Maya", "Mei", "Milo", "Nadia", "Nia",
    "Noah", "Omar", "Oona", "Priya", "Quinn", "Rafa", "Rosa", "Ruth", "Sami", "Sana", "Theo",
    "Tomas", "Uma", "Vera", "Wren", "Yara", "Yusuf", "Zane", "Zoe",
];

pub const LAST_NAMES: &[&str] = &[
    "Abara", "Berg", "Castro", "Dube", "Eriksen", "Fischer", "Garcia", "Haddad", "Ito", "Jensen",
    "Kim", "Kowalski", "Lind", "Moreau", "Nakamura", "Novak", "Okafor", "Petrov", "Quispe",
    "Rossi", "Sato", "Silva", "Tan", "Ueda", "Varga", "Weber", "Xu", "Yilmaz", "Zhang", "Mensah",
    "Larsen", "Costa",
];

pub const BIOS: &[&str] = &[
    "Writing software, mostly in Rust.",
    "Designer. Type nerd. Grid enthusiast.",
    "Coffee first, then compilers.",
    "Product at a small company you haven't heard of yet.",
    "Photographer. Trains, cities, light.",
    "Teaching kids to code on weekends.",
    "Distributed systems and long walks.",
    "Reading more than I write.",
    "Building tools for people who build tools.",
    "Runner, cook, occasional poet.",
    "Infrastructure by day, synthesizers by night.",
    "Here for the conversations.",
];

const OPENERS: &[&str] = &[
    "Hot take:",
    "Today I learned",
    "Reminder:",
    "Honest question:",
    "Small win:",
    "Unpopular opinion:",
    "Weekend project:",
    "Thinking about how",
    "Finally shipped",
    "Can't stop thinking about",
];

const SUBJECTS: &[&str] = &[
    "the borrow checker",
    "our new design system",
    "SQLite in production",
    "keyset pagination",
    "a good error message",
    "the morning light",
    "my sourdough starter",
    "tiny pull requests",
    "WebAssembly in the browser",
    "a 1px hairline",
    "the last train home",
    "async Rust",
    "flat white coffee",
    "variable fonts",
    "writing tests first",
    "a quiet Sunday",
];

const PREDICATES: &[&str] = &[
    "is underrated.",
    "changed how I work.",
    "deserves more attention.",
    "made my week.",
    "is harder than it looks.",
    "is simply beautiful.",
    "saved us hours.",
    "is worth learning properly.",
    "still surprises me.",
    "finally clicked for me.",
    "is the real productivity hack.",
];

const AFTERTHOUGHTS: &[&str] = &[
    "Anyone else?",
    "More on this later.",
    "Thoughts?",
    "No notes.",
    "Highly recommend.",
    "Ask me how I know.",
    "Long thread incoming.",
    "That's it, that's the post.",
];

const TAGS: &[&str] = &[
    "rustlang",
    "design",
    "sqlite",
    "photography",
    "webdev",
    "coffee",
    "typography",
    "buildinpublic",
    "opensource",
    "productdesign",
    "databases",
    "music",
    "running",
    "books",
];

/// Hashtags that spike in the last day, so the demo has something trending.
pub const SPIKE_TAGS: &[&str] = &["solareclipse", "rustconf", "launchday"];

/// A short, plausible post. Sometimes mentions `mention` or adds a hashtag.
pub fn post_body(rng: &mut StdRng, mention: Option<&str>) -> String {
    let pick =
        |rng: &mut StdRng, list: &[&'static str]| list.choose(rng).copied().unwrap_or_default();
    let mut body = format!(
        "{} {} {}",
        pick(rng, OPENERS),
        pick(rng, SUBJECTS),
        pick(rng, PREDICATES)
    );
    if rng.gen_bool(0.35) {
        body.push(' ');
        body.push_str(pick(rng, AFTERTHOUGHTS));
    }
    if let Some(user) = mention {
        body = format!("@{user} {body}");
    }
    if rng.gen_bool(0.15) {
        body.push_str(" #");
        body.push_str(pick(rng, TAGS));
    }
    body
}

/// Things people say in direct messages.
pub const CHAT_LINES: &[&str] = &[
    "hey! are you around this weekend?",
    "yes, saturday works",
    "did you see the thread about sqlite in production?",
    "ha, I was just reading it",
    "honestly the WAL mode part convinced me",
    "coffee tomorrow?",
    "sure, 10 at the usual place",
    "running 5 min late, sorry",
    "no worries",
    "that photo you posted is unreal",
    "thank you!! it was a lucky morning",
    "what lens was that?",
    "35mm, nothing fancy",
    "can you send me the link again?",
    "here: the talk starts around minute 12",
    "ok watching now",
    "that's a really good point actually",
    "I hadn't thought about it that way",
    "lol",
    "😂",
    "same",
    "how did the interview go?",
    "pretty well I think! they asked a lot about async rust",
    "you'll get it",
    "fingers crossed",
    "are we still on for thursday?",
    "yep, I'll book the table",
    "perfect",
    "I finally finished the book you recommended",
    "and??",
    "the last chapter wrecked me",
    "right?? told you",
    "do you have notes from the meeting?",
    "sending them over in a sec",
    "got them, thanks",
    "this is going to take longer than we thought",
    "let's split it into two releases then",
    "good idea",
    "happy birthday!! 🎉",
    "thank you 🙏",
    "I made the sourdough again",
    "post a picture!",
    "it collapsed a bit but it tastes great",
    "that counts",
    "the new design looks so clean",
    "the orange accent is a nice touch",
    "are you going to the meetup?",
    "probably, if I finish this bug first",
    "what bug?",
    "a race condition in the reconnect logic. classic",
    "ah the fun kind",
    "found it. it was the cache all along",
    "it's always the cache",
    "night!",
    "talk tomorrow",
    "on my way",
    "just landed",
    "welcome back!",
    "ok that's hilarious",
    "can't stop thinking about that pasta place",
    "we should go again",
    "next week?",
    "deal",
    "sounds good to me",
    "let me check and get back to you",
    "sorry, missed this earlier",
    "no rush",
    "this made my day",
];

/// Group conversation names.
pub const GROUP_TITLES: &[&str] = &[
    "Weekend climbers",
    "Rust study group",
    "Book club",
    "Trip planning ✈️",
];

/// Story captions (some stories have none).
pub const STORY_CAPTIONS: &[&str] = &[
    "",
    "",
    "",
    "golden hour",
    "Morning light from the studio",
    "Swatches for the new identity",
    "Sunday reset",
    "On the way to the conference",
    "Can't stop looking at this sky",
    "Test print #3",
    "Back home",
    "Color study, day 12",
    "View from the 14th floor",
    "Late night at the office",
    "This palette though",
    "First coffee, first commit",
];
