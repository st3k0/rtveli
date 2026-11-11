import RtveliKit
import SwiftUI

/// An agent's words, as Markdown. Equal text draws nothing again, so while a reply streams in
/// only the message that grows is redrawn, and within it only its last block changes.
struct MarkdownView: View, Equatable {
    let text: String
    /// Still arriving: a caret follows the last word.
    let streaming: Bool

    var body: some View {
        let blocks = markdownBlocks(text)
        VStack(alignment: .leading, spacing: 8) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { index, block in
                MarkdownBlockView(block: block, caret: streaming && index == blocks.count - 1)
            }
            if streaming, blocks.isEmpty { Text(verbatim: "▍").foregroundStyle(.secondary) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct MarkdownBlockView: View, Equatable {
    let block: MarkdownBlock
    let caret: Bool

    var body: some View {
        switch block {
        case .paragraph(let text):
            line(text)
        case .heading(let level, let text):
            line(text).font(level <= 1 ? .title3.bold() : level == 2 ? .headline : .subheadline.weight(.semibold))
                .padding(.top, 2)
        case .list(let items):
            VStack(alignment: .leading, spacing: 4) {
                ForEach(Array(items.enumerated()), id: \.offset) { index, item in
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text(item.marker).foregroundStyle(.secondary).monospacedDigit()
                        line(item.text, caret: caret && index == items.count - 1)
                    }
                    .padding(.leading, CGFloat(item.depth) * 16)
                }
            }
        case .code(_, let text):
            CodeBlock(text: text)
        case .quote(let text):
            line(text).foregroundStyle(.secondary)
                .padding(.leading, 10)
                .overlay(alignment: .leading) { Rectangle().fill(Theme.border).frame(width: 2) }
        case .table(let header, let rows):
            ScrollView(.horizontal, showsIndicators: false) {
                Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 6) {
                    GridRow {
                        ForEach(Array(header.enumerated()), id: \.offset) { _, cell in line(cell).fontWeight(.semibold) }
                    }
                    Divider()
                    ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                        GridRow {
                            ForEach(Array(row.enumerated()), id: \.offset) { _, cell in line(cell) }
                        }
                    }
                }
                .font(.callout)
                .padding(10)
            }
            .background(Theme.tone.opacity(0.5), in: RoundedRectangle(cornerRadius: 10))
        case .rule:
            Divider()
        }
    }

    private func line(_ text: String, caret: Bool? = nil) -> Text {
        let words = Text(inlineMarkdown(text))
        return caret ?? self.caret ? words + Text(verbatim: " ▍").foregroundStyle(.secondary) : words
    }
}

/// Fenced code: as it was written, scrolling sideways, with a button that copies it.
private struct CodeBlock: View {
    let text: String
    @State private var copied = false

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            Text(text).font(.callout.monospaced()).textSelection(.enabled)
                .padding(.horizontal, 12).padding(.vertical, 10)
                .padding(.trailing, 28)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.tone, in: RoundedRectangle(cornerRadius: 10))
        .overlay(alignment: .topTrailing) {
            Button {
                UIPasteboard.general.string = text
                copied = true
                Task {
                    try? await Task.sleep(for: .seconds(1.5))
                    copied = false
                }
            } label: {
                Image(systemName: copied ? "checkmark" : "doc.on.doc").imageScale(.small)
                    .padding(8)
            }
            .foregroundStyle(.secondary)
            .accessibilityLabel(copied ? tr("Copied") : tr("Copy code"))
        }
    }
}
