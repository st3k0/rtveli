import Foundation
import os

// Translations, keyed by the English, as the desktop app's (`crates/rtveli-i18n`) and the web
// client's: a word through `tr`, a sentence with named placeholders through `trf`, a count
// through `trn`, and `mark` for a string translated where it's shown. A language's words come
// from the server (`/locales/<id>.json`); what it lacks stays English.
//
// `locales/template.json` is built by reading these calls out of the source, so a call takes a
// plain string literal first: no interpolation, no argument label, no constant in its place.

/// A language Rtveli speaks: its id ("en", "ka") and its own name.
public struct Language: Decodable, Hashable, Sendable, Identifiable {
    public var id: String
    public var name: String

    public init(id: String, name: String) {
        self.id = id
        self.name = name
    }

    public static let english = Language(id: "en", name: "English")
}

/// A string's words: one text, or (for a count) a text per plural form.
enum WordEntry: Decodable, Sendable {
    case text(String)
    case forms([String: String])

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let text = try? c.decode(String.self) {
            self = .text(text)
        } else {
            self = .forms(try c.decode([String: String].self))
        }
    }

    var isEmpty: Bool {
        switch self {
        case .text(let text): text.trimmingCharacters(in: .whitespaces).isEmpty
        case .forms(let forms): forms.values.allSatisfy { $0.trimmingCharacters(in: .whitespaces).isEmpty }
        }
    }
}

/// The words in use, for the whole app.
public enum I18n {
    struct Words: Sendable {
        var id = "en"
        var map: [String: WordEntry] = [:]
        var marked = false

        init(id: String = "en", map: [String: WordEntry] = [:], marked: Bool = false) {
            self.id = id
            self.map = map
            self.marked = marked
        }

        /// A language's words from its file; what's empty there stays English.
        init(id: String, json: Data) {
            self.init(id: id, map: I18n.read(json))
        }
    }

    static let words = OSAllocatedUnfairLock(initialState: Words())

    static func read(_ json: Data) -> [String: WordEntry] {
        ((try? JSONDecoder().decode(LossyWords.self, from: json))?.map ?? [:]).filter { !$0.value.isEmpty }
    }

    /// The language in use.
    public static var languageID: String { words.withLock { $0.id } }

    /// Use this language's words from now on: `json` is its file, the English to its words.
    public static func use(language id: String, json: Data) {
        let fresh = Words(id: id, json: json)
        words.withLock { $0 = fresh }
    }

    public static func useEnglish() {
        words.withLock { $0 = Words() }
    }

    /// Every string that goes through here comes back ⟦marked⟧, to check what's translatable.
    public static func useMarked() {
        words.withLock { $0 = Words(id: "en", map: [:], marked: true) }
    }

    /// The first of `wanted` (a chosen language, or the system's, best first) that `languages`
    /// has; English otherwise.
    public static func pick(_ wanted: [String], from languages: [Language]) -> String {
        for want in wanted {
            let base = want.lowercased().split(whereSeparator: { "-_.".contains($0) }).first.map(String.init) ?? ""
            if languages.contains(where: { $0.id == base }) { return base }
        }
        return "en"
    }

    /// A words file that keeps what it can read.
    private struct LossyWords: Decodable {
        var map: [String: WordEntry] = [:]

        private struct Key: CodingKey {
            var stringValue: String
            var intValue: Int? { nil }
            init(stringValue: String) { self.stringValue = stringValue }
            init?(intValue: Int) { nil }
        }

        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: Key.self)
            for key in c.allKeys {
                if let entry = try? c.decode(WordEntry.self, forKey: key) { map[key.stringValue] = entry }
            }
        }
    }
}

/// The words for `text` in the language in use.
public func tr(_ text: String) -> String {
    I18n.words.withLock { $0.say(text) }
}

/// `tr`, then each `{name}` in it replaced with its value.
public func trf(_ text: String, _ args: [String: String]) -> String {
    fill(tr(text), args)
}

/// A count's words: the language's form for `n`, by its plural rules. `{n}` is the count, unless
/// `args` gives an `n` of its own ("1,204"). Translations are keyed by the English `other` form.
public func trn(_ n: Int, _ one: String, _ other: String, _ args: [String: String] = [:]) -> String {
    I18n.words.withLock { $0.count(n, one, other, args) }
}

extension I18n.Words {
    func say(_ text: String) -> String {
        if marked { return "\u{27e6}\(text)\u{27e7}" }
        if case .text(let said) = map[text] { return said }
        return text
    }

    func count(_ n: Int, _ one: String, _ other: String, _ args: [String: String]) -> String {
        let english = n == 1 ? one : other
        var text = english
        if marked {
            text = "\u{27e6}\(english)\u{27e7}"
        } else if case .text(let said) = map[other] {
            text = said
        } else if case .forms(let forms) = map[other], let said = forms[plural(id, n)] ?? forms["other"],
            !said.trimmingCharacters(in: .whitespaces).isEmpty
        {
            text = said
        }
        var all = args
        if all["n"] == nil { all["n"] = String(n) }
        return fill(text, all)
    }
}

/// Marks a string to translate where it's defined, for one translated where it's shown.
public func mark(_ text: String) -> String { text }

func fill(_ text: String, _ args: [String: String]) -> String {
    var text = text
    for (name, value) in args {
        text = text.replacingOccurrences(of: "{\(name)}", with: value)
    }
    return text
}

/// The CLDR plural form of a whole number in a language: "one", "few", "other"… The same rules
/// as the desktop app's (`plural` in `crates/rtveli-i18n/src/lib.rs`).
public func plural(_ id: String, _ n: Int) -> String {
    let n = abs(n)
    let (n10, n100) = (n % 10, n % 100)
    switch id {
    case "ja", "zh", "ko", "vi", "th", "id", "ms", "lo", "my":
        return "other"
    case "fr", "hi", "bn", "fa", "hy", "pa":
        return n <= 1 ? "one" : "other"
    case "ru", "uk", "be", "sr", "hr", "bs":
        if n10 == 1 && n100 != 11 { return "one" }
        if (2...4).contains(n10) && !(12...14).contains(n100) { return "few" }
        return "many"
    case "pl":
        if n == 1 { return "one" }
        if (2...4).contains(n10) && !(12...14).contains(n100) { return "few" }
        return "many"
    case "cs", "sk":
        return n == 1 ? "one" : (2...4).contains(n) ? "few" : "other"
    case "lt":
        if n10 == 1 && !(11...19).contains(n100) { return "one" }
        if (2...9).contains(n10) && !(11...19).contains(n100) { return "few" }
        return "other"
    case "lv":
        if n10 == 0 || (11...19).contains(n100) { return "zero" }
        if n10 == 1 && n100 != 11 { return "one" }
        return "other"
    case "ro":
        if n == 1 { return "one" }
        if n == 0 || (2...19).contains(n100) { return "few" }
        return "other"
    case "he":
        return n == 1 ? "one" : n == 2 ? "two" : "other"
    case "ar":
        if n == 0 { return "zero" }
        if n == 1 { return "one" }
        if n == 2 { return "two" }
        if (3...10).contains(n100) { return "few" }
        if (11...99).contains(n100) { return "many" }
        return "other"
    case "cy":
        switch n {
        case 0: return "zero"
        case 1: return "one"
        case 2: return "two"
        case 3: return "few"
        case 6: return "many"
        default: return "other"
        }
    case "ga":
        switch n {
        case 1: return "one"
        case 2: return "two"
        case 3...6: return "few"
        case 7...10: return "many"
        default: return "other"
        }
    case "sl":
        switch n100 {
        case 1: return "one"
        case 2: return "two"
        case 3, 4: return "few"
        default: return "other"
        }
    default:
        return n == 1 ? "one" : "other"
    }
}
