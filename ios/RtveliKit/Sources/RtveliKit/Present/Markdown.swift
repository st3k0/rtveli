import Foundation

// Markdown, as much of it as agents write: paragraphs, headings, lists and task lists, fenced
// code, quotes, tables and rules, with Foundation reading what's inside a line (bold, italics, code, links);
// diagrams and maths are found in `Maths.swift`.
// Blocks compare equal when their text does, so while a reply streams in only its last block
// is drawn again.

public enum MarkdownBlock: Equatable, Sendable {
    /// Lines of text; a line break in it is a line break shown.
    case paragraph(String)
    case heading(level: Int, text: String)
    case list([ListItem])
    /// Fenced code. A fence still open (a reply mid-stream) holds what there is so far.
    case code(language: String?, text: String)
    case quote(String)
    /// A table; `align` has each column's alignment, from the rule under its header.
    case table(header: [String], rows: [[String]], align: [Align] = [])
    case rule

    public struct ListItem: Equatable, Sendable {
        /// "•", or a number with its dot.
        public var marker: String
        public var text: String
        /// How far in it sits: 0 for the outermost.
        public var depth: Int
        /// A task's box, ticked or not (`- [x] done`, `- [ ] to do`); nil when it isn't one.
        public var checked: Bool? = nil
    }

    /// `|:--|` (or no colon) the start, `|--:|` the end, `|:-:|` the middle.
    public enum Align: Equatable, Sendable {
        case leading, center, trailing
    }
}

/// Split `text` into blocks.
public func markdownBlocks(_ text: String) -> [MarkdownBlock] {
    let lines = text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
    var out: [MarkdownBlock] = []
    var paragraph: [String] = []
    func flush() {
        if !paragraph.isEmpty {
            // A paragraph that is one display equation is drawn, as a ```math fence is.
            if let tex = displayMath(paragraph) {
                out.append(.code(language: "math", text: tex))
            } else {
                out.append(.paragraph(paragraph.joined(separator: "\n")))
            }
            paragraph = []
        }
    }
    var i = 0
    while i < lines.count {
        let line = lines[i]
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        if let fence = fenceMark(trimmed) {
            flush()
            let language = trimmed.dropFirst(fence.count).trimmingCharacters(in: .whitespaces)
            var code: [String] = []
            i += 1
            while i < lines.count, !lines[i].trimmingCharacters(in: .whitespaces).hasPrefix(fence) {
                code.append(lines[i])
                i += 1
            }
            // Past the closing fence, if it has come.
            i += 1
            out.append(.code(language: language.isEmpty ? nil : language, text: code.joined(separator: "\n")))
            continue
        }
        if trimmed.isEmpty {
            flush()
        } else if let (level, title) = heading(trimmed) {
            flush()
            out.append(.heading(level: level, text: title))
        } else if isRule(trimmed) {
            flush()
            out.append(.rule)
        } else if trimmed.hasPrefix(">") {
            flush()
            var quoted: [String] = []
            while i < lines.count, lines[i].trimmingCharacters(in: .whitespaces).hasPrefix(">") {
                let inner = lines[i].trimmingCharacters(in: .whitespaces).dropFirst()
                quoted.append(inner.hasPrefix(" ") ? String(inner.dropFirst()) : String(inner))
                i += 1
            }
            out.append(.quote(quoted.joined(separator: "\n")))
            continue
        } else if listItem(line) != nil {
            flush()
            var items: [MarkdownBlock.ListItem] = []
            // The number each depth's list is at: numbers count on from a list's first, as the
            // desktop and web client number them.
            var numbers: [Int: Int] = [:]
            while i < lines.count {
                if var item = listItem(lines[i]) {
                    numbers = numbers.filter { $0.key <= item.depth }
                    if let written = Int(item.marker.dropLast()) {
                        let number = numbers[item.depth].map { $0 + 1 } ?? written
                        numbers[item.depth] = number
                        item.marker = "\(number)."
                    } else {
                        numbers[item.depth] = nil
                    }
                    items.append(item)
                } else if !lines[i].trimmingCharacters(in: .whitespaces).isEmpty, lines[i].hasPrefix(" "), !items.isEmpty {
                    // An indented line carries the item above on: one item, wrapped where it's shown (as the web client reads it).
                    items[items.count - 1].text += " " + lines[i].trimmingCharacters(in: .whitespaces)
                } else {
                    break
                }
                i += 1
            }
            out.append(.list(items))
            continue
        } else if trimmed.contains("|"), i + 1 < lines.count, isTableRule(lines[i + 1]) {
            flush()
            let header = cells(trimmed)
            let align = cells(lines[i + 1]).map(alignment)
            var rows: [[String]] = []
            i += 2
            while i < lines.count, lines[i].contains("|"), !lines[i].trimmingCharacters(in: .whitespaces).isEmpty {
                rows.append(cells(lines[i]))
                i += 1
            }
            out.append(.table(header: header, rows: rows, align: align))
            continue
        } else {
            paragraph.append(trimmed)
        }
        i += 1
    }
    flush()
    return out
}

/// What's inside a line: bold, italics, code and links, as an attributed string. Text that
/// doesn't read as Markdown (a reply mid-stream, with a `**` still open) shows as it is.
public func inlineMarkdown(_ text: String) -> AttributedString {
    let options = AttributedString.MarkdownParsingOptions(
        allowsExtendedAttributes: false, interpretedSyntax: .inlineOnlyPreservingWhitespace,
        failurePolicy: .returnPartiallyParsedIfPossible)
    return (try? AttributedString(markdown: text, options: options)) ?? AttributedString(text)
}

/// The fence a line opens, "```" or "~~~" (or longer).
private func fenceMark(_ trimmed: String) -> String? {
    for mark in ["`", "~"] {
        let run = trimmed.prefix { String($0) == mark }
        if run.count >= 3 { return String(run) }
    }
    return nil
}

private func heading(_ trimmed: String) -> (Int, String)? {
    let hashes = trimmed.prefix { $0 == "#" }.count
    guard (1...6).contains(hashes) else { return nil }
    let rest = trimmed.dropFirst(hashes)
    guard rest.hasPrefix(" ") else { return nil }
    return (hashes, rest.trimmingCharacters(in: .whitespaces))
}

private func isRule(_ trimmed: String) -> Bool {
    let marks = trimmed.filter { !$0.isWhitespace }
    guard marks.count >= 3, let first = marks.first, "-*_".contains(first) else { return false }
    return marks.allSatisfy { $0 == first }
}

/// A list's line: "- text", "* text", "1. text", indented or not.
private func listItem(_ line: String) -> MarkdownBlock.ListItem? {
    let indent = line.prefix { $0 == " " || $0 == "\t" }
    let rest = line.dropFirst(indent.count)
    let width = indent.reduce(0) { $0 + ($1 == "\t" ? 4 : 1) }
    let depth = min(width / 2, 4)
    if let first = rest.first, "-*+".contains(first), rest.dropFirst().hasPrefix(" ") {
        return task(.init(marker: "•", text: rest.dropFirst(2).trimmingCharacters(in: .whitespaces), depth: depth))
    }
    let digits = rest.prefix { $0.isASCII && $0.isNumber }
    let after = rest.dropFirst(digits.count)
    if !digits.isEmpty, digits.count <= 9, let dot = after.first, ".)".contains(dot), after.dropFirst().hasPrefix(" ") {
        return task(.init(marker: "\(digits).", text: after.dropFirst(2).trimmingCharacters(in: .whitespaces), depth: depth))
    }
    return nil
}

/// The item as a task when its words start with `[ ]` or `[x]` and a space.
private func task(_ item: MarkdownBlock.ListItem) -> MarkdownBlock.ListItem {
    for (box, checked) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] where item.text.hasPrefix(box) {
        var task = item
        task.text = item.text.dropFirst(box.count).trimmingCharacters(in: .whitespaces)
        task.checked = checked
        return task
    }
    return item
}

private func alignment(_ rule: String) -> MarkdownBlock.Align {
    let end = rule.count > 1 && rule.hasSuffix(":")
    return rule.hasPrefix(":") && end ? .center : end ? .trailing : .leading
}

/// The line under a table's header: dashes between bars, with colons for alignment.
private func isTableRule(_ line: String) -> Bool {
    let trimmed = line.trimmingCharacters(in: .whitespaces)
    guard trimmed.contains("-"), trimmed.contains("|") || trimmed.hasPrefix(":") || trimmed.hasPrefix("-") else {
        return false
    }
    return trimmed.allSatisfy { "-:| ".contains($0) } && trimmed.contains("|")
}

private func cells(_ line: String) -> [String] {
    var trimmed = Substring(line.trimmingCharacters(in: .whitespaces))
    if trimmed.hasPrefix("|") { trimmed = trimmed.dropFirst() }
    if trimmed.hasSuffix("|") { trimmed = trimmed.dropLast() }
    return trimmed.split(separator: "|", omittingEmptySubsequences: false).map {
        $0.trimmingCharacters(in: .whitespaces)
    }
}
