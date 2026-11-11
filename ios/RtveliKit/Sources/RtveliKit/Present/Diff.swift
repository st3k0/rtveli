import Foundation

// Diffs, as the web client draws them (`diff`, `patchLines`, `textLines` in `app.js`): whole
// texts compared line by line, or a patch's hunks.

/// One line of a change.
public struct DiffLine: Equatable, Sendable {
    public enum Kind: Equatable, Sendable {
        case added, removed, same
    }

    public var kind: Kind
    public var text: String

    public init(_ kind: Kind, _ text: String) {
        self.kind = kind
        self.text = text
    }
}

/// A file's change, line by line.
public struct FileDiff: Equatable, Sendable {
    public var lines: [DiffLine]
    public var added: Int
    public var removed: Int

    /// How many lines show before "more".
    public static let folded = 40

    public init(_ edit: FileEdit) {
        if let patch = edit.diff {
            lines = patchLines(patch)
        } else if let old = edit.oldText {
            lines = textLines(old, edit.newText)
        } else {
            // A new file: all of it added.
            var text = edit.newText
            if text.hasSuffix("\n") { text.removeLast() }
            lines = text.split(separator: "\n", omittingEmptySubsequences: false).map { DiffLine(.added, String($0)) }
        }
        added = lines.filter { $0.kind == .added }.count
        removed = lines.filter { $0.kind == .removed }.count
    }

    /// A file's path as shown: its last three parts.
    public static func shortPath(_ path: String) -> String {
        path.split(separator: "/").suffix(3).joined(separator: "/")
    }
}

/// A unified diff's lines, without its file headers; a hunk's header shows as "⋯".
func patchLines(_ patch: String) -> [DiffLine] {
    patch.split(separator: "\n", omittingEmptySubsequences: true).compactMap { line -> DiffLine? in
        if line.hasPrefix("+++") || line.hasPrefix("---") || line.hasPrefix("\\") { return nil }
        if line.hasPrefix("@@") { return DiffLine(.same, "⋯") }
        let text = String(line.dropFirst())
        switch line.first {
        case "+": return DiffLine(.added, text)
        case "-": return DiffLine(.removed, text)
        default: return DiffLine(.same, text)
        }
    }
}

/// A longest-common-subsequence diff of two texts, enough for the edits agents make.
func textLines(_ before: String, _ after: String) -> [DiffLine] {
    let a = before.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
    let b = after.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
    // Too big to compare line by line: show what it became.
    if a.count * b.count > 250_000 { return b.map { DiffLine(.added, $0) } }
    var table = Array(repeating: Array(repeating: 0, count: b.count + 1), count: a.count + 1)
    for i in stride(from: a.count - 1, through: 0, by: -1) {
        for j in stride(from: b.count - 1, through: 0, by: -1) {
            table[i][j] = a[i] == b[j] ? table[i + 1][j + 1] + 1 : max(table[i + 1][j], table[i][j + 1])
        }
    }
    var out: [DiffLine] = []
    var (i, j) = (0, 0)
    while i < a.count || j < b.count {
        if i < a.count, j < b.count, a[i] == b[j] {
            out.append(DiffLine(.same, a[i]))
            i += 1
            j += 1
        } else if i < a.count, j >= b.count || table[i + 1][j] >= table[i][j + 1] {
            // Removed lines before added ones, as diffs read.
            out.append(DiffLine(.removed, a[i]))
            i += 1
        } else {
            out.append(DiffLine(.added, b[j]))
            j += 1
        }
    }
    // The empty line after a last line break isn't a line.
    if out.last?.text == "" { out.removeLast() }
    return out
}
