import Foundation

// Maths in Markdown, found by rune-kit's rules (its `markdown/parser/math.rs`, after OpenCode's
// `marked-parser.tsx`), so `$0.60 to $12.50`, `$5.00/$6.00` and `$HOME/$USER` stay text. The
// desktop draws with rune-kit, and the web client finds the same maths (`mathSpans` in `app.js`):
// change them together. The server draws what's found (`POST /api/render`).

/// Inline maths as written in a block's text.
public struct InlineMath: Equatable, Sendable {
    /// As written, delimiters and all: what shows until it's drawn, or when it can't be.
    public var source: String
    /// What's drawn.
    public var tex: String
    /// `$$…$$` in a line keeps display style.
    public var display: Bool
}

/// The inline maths in `text`, a block's text (a paragraph, a heading, a list item or a cell), as
/// UTF-8 byte ranges of its source.
public func mathSpans(_ text: String) -> [Range<Int>] {
    guard text.contains("$") || text.contains("\\(") else { return [] }
    let s = Array(text.utf8)
    let opaque = opaqueSpans(s)
    var start = 0
    while start < s.count, isSpace(s[start]) { start += 1 }
    // CommonMark starts the text after an escape's backslash.
    if start + 1 < s.count, s[start] == 0x5C, isPunct(s[start + 1]) { start += 1 }
    var found: [Range<Int>] = []
    scan(s, start, s.count, opaque, &found)
    if found.isEmpty { return found }
    // Never across an emphasis or link's edge: only around one, or inside one.
    let marks = markupSpans(text, opaque)
    func apart(_ a: Range<Int>, _ b: Range<Int>) -> Bool { a.upperBound <= b.lowerBound || b.upperBound <= a.lowerBound }
    func holds(_ a: Range<Int>, _ b: Range<Int>) -> Bool { a.lowerBound <= b.lowerBound && b.upperBound <= a.upperBound }
    return found.filter { m in marks.allSatisfy { apart($0, m) || holds(m, $0) || holds($0, m) } }
}

/// The first placeholder `maskMaths` writes; the n-th maths is this plus n.
let mathPlaceholderBase: UInt32 = 0xE000
private let mathPlaceholderLast: UInt32 = 0xF8FF

/// `text` with each inline maths in it replaced by one placeholder character, so Markdown reads
/// around it (bold or a link may hold maths), and the maths in order. Text that already uses the
/// placeholders' characters is left alone.
public func maskMaths(_ text: String) -> (text: String, maths: [InlineMath]) {
    let spans = mathSpans(text)
    if spans.isEmpty || text.unicodeScalars.contains(where: { (mathPlaceholderBase...mathPlaceholderLast).contains($0.value) }) {
        return (text, [])
    }
    let bytes = Array(text.utf8)
    var out: [UInt8] = []
    var maths: [InlineMath] = []
    var at = 0
    for span in spans.prefix(Int(mathPlaceholderLast - mathPlaceholderBase)) {
        out += bytes[at..<span.lowerBound]
        let source = String(decoding: bytes[span], as: UTF8.self)
        let placeholder = Unicode.Scalar(mathPlaceholderBase + UInt32(maths.count)).map { String(Character($0)) } ?? ""
        out += Array(placeholder.utf8)
        maths.append(InlineMath(source: source, tex: mathTex(source), display: source.hasPrefix("$$")))
        at = span.upperBound
    }
    out += bytes[at...]
    return (String(decoding: out, as: UTF8.self), maths)
}

/// Which maths a placeholder `maskMaths` wrote stands for.
public func mathIndex(_ scalar: Unicode.Scalar) -> Int? {
    (mathPlaceholderBase...mathPlaceholderLast).contains(scalar.value) ? Int(scalar.value - mathPlaceholderBase) : nil
}

/// The TeX of inline maths as written.
func mathTex(_ raw: String) -> String {
    let cut = raw.hasPrefix("$$") || raw.hasPrefix("\\(") ? 2 : 1
    return String(raw.dropFirst(cut).dropLast(cut)).trimmingCharacters(in: .whitespaces)
}

/// The TeX of a paragraph that is one display equation (its lines trimmed), or nil: `$$` (or `$`,
/// `\[`) alone on its first line and its closer alone on its last, or one line that is a whole
/// `$$…$$`.
func displayMath(_ lines: [String]) -> String? {
    if lines.count == 1 {
        let s = Array(lines[0].utf8)
        guard s.count > 4, s[0] == 0x24, s[1] == 0x24, displayAt(s, 0, s.count) == s.count else { return nil }
        return String(decoding: s[2..<(s.count - 2)], as: UTF8.self)
    }
    let closers = ["$$": "$$", "$": "$", "\\[": "\\]"]
    guard let closer = closers[lines[0]], lines.count >= 3, lines[lines.count - 1] == closer else { return nil }
    let body = lines[1..<(lines.count - 1)]
    return body.contains { !$0.isEmpty } ? body.joined(separator: "\n") : nil
}

private func isAlnum(_ c: UInt8) -> Bool { (0x30...0x39).contains(c) || (0x41...0x5A).contains(c) || (0x61...0x7A).contains(c) }
private func isSpace(_ c: UInt8) -> Bool { c == 0x20 || c == 0x09 || c == 0x0A || c == 0x0C || c == 0x0D }
private func isPunct(_ c: UInt8) -> Bool {
    (0x21...0x2F).contains(c) || (0x3A...0x40).contains(c) || (0x5B...0x60).contains(c) || (0x7B...0x7E).contains(c)
}
private func at(_ s: [UInt8], _ i: Int) -> UInt8? { i < s.count ? s[i] : nil }

/// Code spans and links written out (`<https://…>`): never maths, and maths never reaches into one.
/// In order, never overlapping.
private func opaqueSpans(_ s: [UInt8]) -> [Range<Int>] {
    var out: [Range<Int>] = []
    var i = 0
    while i < s.count {
        if s[i] == 0x5C {
            i += 2
        } else if s[i] == 0x60 {
            // A run of backticks to the next run as long; a run without one is text.
            var n = i
            while n < s.count, s[n] == 0x60 { n += 1 }
            let width = n - i
            var j = n
            var close: Int?
            while j < s.count {
                guard s[j] == 0x60 else {
                    j += 1
                    continue
                }
                var k = j
                while k < s.count, s[k] == 0x60 { k += 1 }
                if k - j == width {
                    close = k
                    break
                }
                j = k
            }
            if let close {
                out.append(i..<close)
                i = close
            } else {
                i = n
            }
        } else if s[i] == 0x3C, let end = autolinkEnd(s, i) {
            out.append(i..<end)
            i = end
        } else {
            i += 1
        }
    }
    return out
}

/// `<scheme:…>` at `i`: its end.
private func autolinkEnd(_ s: [UInt8], _ i: Int) -> Int? {
    var j = i + 1
    guard j < s.count, (0x41...0x5A).contains(s[j] & ~0x20) else { return nil }
    while j < s.count, isAlnum(s[j]) || s[j] == 0x2B || s[j] == 0x2E || s[j] == 0x2D { j += 1 }
    guard j - i - 1 >= 2, j - i - 1 <= 32, at(s, j) == 0x3A else { return nil }
    while j < s.count, s[j] != 0x3E, s[j] != 0x3C, !isSpace(s[j]) { j += 1 }
    return at(s, j) == 0x3E ? j + 1 : nil
}

/// rune-kit's `scan`: maths in s[start, end), skipping `opaque`.
private func scan(_ s: [UInt8], _ start: Int, _ end: Int, _ opaque: [Range<Int>], _ out: inout [Range<Int>]) {
    var i = start
    var next = 0
    // Every `\(` at `i` with `i + 2 <= noClose` has no `\)` before its line ends.
    var noClose = 0
    while i < end {
        while next < opaque.count, opaque[next].upperBound <= i { next += 1 }
        if next < opaque.count, opaque[next].lowerBound <= i {
            i = opaque[next].upperBound
            continue
        }
        if i == start, escaped(s, i) {
            i += 1
            continue
        }
        var found: Int?
        switch s[i] {
        case 0x5C where at(s, i + 1) == 0x28:
            if i + 2 > noClose {
                switch parenAt(s, i, end) {
                case .success(let e): found = e
                case .failure(let stop): noClose = stop.at
                }
            }
        case 0x5C:
            // An escape: the next character is text.
            i += at(s, i + 1).map(isPunct) == true ? 2 : 1
            continue
        case 0x24 where at(s, i + 1) == 0x24: found = displayAt(s, i, end)
        case 0x24: found = inlineAt(s, i, end)
        default: break
        }
        if let e = found, !(next < opaque.count && opaque[next].lowerBound < e) {
            out.append(i..<e)
            i = e
        } else if s[i] == 0x24 {
            // A run of `$` that opens nothing is text, all of it.
            while i < end, s[i] == 0x24 { i += 1 }
        } else {
            i += 1
        }
    }
}

private func escaped(_ s: [UInt8], _ i: Int) -> Bool {
    var n = 0
    while i - n - 1 >= 0, s[i - n - 1] == 0x5C { n += 1 }
    return n % 2 == 1
}

private struct NoClose: Error {
    var at: Int
}

/// `\(…\)` at `i`, on one line: its end, nil when empty; or where the search for `\)` stopped.
private func parenAt(_ s: [UInt8], _ i: Int, _ end: Int) -> Result<Int?, NoClose> {
    var j = i + 2
    while j < end {
        if s[j] == 0x0A { return .failure(NoClose(at: j)) }
        if s[j] == 0x5C, at(s, j + 1) == 0x29 {
            return .success(s[(i + 2)..<j].contains { !isSpace($0) } ? j + 2 : nil)
        }
        j += s[j] == 0x5C ? 2 : 1
    }
    return .failure(NoClose(at: j))
}

/// `$$…$$` at `i`, on one line, its TeX not empty: its end.
private func displayAt(_ s: [UInt8], _ i: Int, _ end: Int) -> Int? {
    if at(s, i + 2) == 0x24 { return nil }
    var j = i + 2
    while j + 1 < end {
        switch s[j] {
        case 0x0A: return nil
        case 0x5C where s[j + 1] == 0x0A: return nil
        case 0x5C: j += 2
        case 0x24 where s[j + 1] == 0x24: return j > i + 2 ? j + 2 : nil
        default: j += 1
        }
    }
    return nil
}

/// `$…$` at `i`: opened before a non-space and not after a letter or digit, closed on the same
/// line after a non-space and not before a word character, with no `$` between. Its end.
private func inlineAt(_ s: [UInt8], _ i: Int, _ end: Int) -> Int? {
    if i > 0, isAlnum(s[i - 1]) { return nil }
    guard let first = at(s, i + 1), !isSpace(first), first != 0x24 else { return nil }
    var j = i + 1
    // Whether the TeX so far ends in a non-space (or an escaped character).
    var solid = false
    while j < end {
        switch s[j] {
        case 0x0A: return nil
        case 0x5C:
            guard j + 1 < end, s[j + 1] != 0x0A else { return nil }
            solid = !isSpace(s[j + 1])
            j += 2
        case 0x24:
            let word = at(s, j + 1).map { isAlnum($0) || $0 == 0x5F || $0 >= 0x80 } ?? false
            return solid && !word ? j + 1 : nil
        case let c:
            solid = !isSpace(c)
            j += 1
        }
    }
    return nil
}

/// Where emphasis and links are, by CommonMark's rules for `*`, `_` and `~` runs, as the
/// desktop's parser reads them: UTF-8 byte ranges.
private func markupSpans(_ text: String, _ opaque: [Range<Int>]) -> [Range<Int>] {
    let s = Array(text.utf8)
    var out: [Range<Int>] = []
    // Links written as [words](address).
    var i = 0
    while i < s.count {
        guard s[i] == 0x5B, let close = s[(i + 1)...].firstIndex(of: 0x5D), at(s, close + 1) == 0x28,
            let end = s[(close + 2)...].firstIndex(where: { $0 == 0x29 || isSpace($0) }), s[end] == 0x29
        else {
            i += 1
            continue
        }
        out.append(i..<(end + 1))
        i = end + 1
    }
    // Each character with where it starts, to read what's either side of a run.
    let scalars = text.unicodeScalars.map { $0 }
    var offsets: [Int] = []
    var o = 0
    for c in scalars {
        offsets.append(o)
        o += String(c).utf8.count
    }
    func space(_ c: Unicode.Scalar?) -> Bool { c.map { $0.properties.isWhitespace } ?? true }
    func punct(_ c: Unicode.Scalar?) -> Bool {
        guard let c else { return false }
        switch c.properties.generalCategory {
        case .connectorPunctuation, .dashPunctuation, .openPunctuation, .closePunctuation, .initialPunctuation,
            .finalPunctuation, .otherPunctuation, .mathSymbol, .currencySymbol, .modifierSymbol, .otherSymbol:
            return true
        default: return false
        }
    }
    var stack: [(ch: Unicode.Scalar, at: Int)] = []
    var k = 0
    var next = 0
    while k < scalars.count {
        let byte = offsets[k]
        while next < opaque.count, opaque[next].upperBound <= byte { next += 1 }
        if next < opaque.count, opaque[next].lowerBound <= byte {
            while k < scalars.count, offsets[k] < opaque[next].upperBound { k += 1 }
            continue
        }
        let ch = scalars[k]
        if ch == "\\" {
            k += 2
            continue
        }
        guard ch == "*" || ch == "_" || ch == "~" else {
            k += 1
            continue
        }
        var j = k
        while j < scalars.count, scalars[j] == ch { j += 1 }
        let before = k > 0 ? scalars[k - 1] : nil
        let after = j < scalars.count ? scalars[j] : nil
        let left = !space(after) && (!punct(after) || space(before) || punct(before))
        let right = !space(before) && (!punct(before) || space(after) || punct(after))
        let opens = ch == "_" ? left && (!right || punct(before)) : left
        let closes = ch == "_" ? right && (!left || punct(after)) : right
        let end = j < scalars.count ? offsets[j] : s.count
        if closes, let index = stack.lastIndex(where: { $0.ch == ch }) {
            out.append(stack[index].at..<end)
            stack.removeSubrange(index...)
        } else if opens {
            stack.append((ch, byte))
        }
        k = j
    }
    return out
}
