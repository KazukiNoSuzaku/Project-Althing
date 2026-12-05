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
];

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
