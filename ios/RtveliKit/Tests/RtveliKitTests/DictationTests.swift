import Foundation
import Testing

@testable import RtveliKit

private let t0 = Date(timeIntervalSince1970: 1_762_862_400)

/// The box as text with `|` where the caret is.
private func shown(_ edit: Dictation.Edit?) -> String? {
    guard let edit else { return nil }
    var text = edit.text
    text.insert("|", at: edit.caretIndex)
    return text
}

@Test func pressingAsksThenListensThenStops() {
    var dictation = Dictation()
    #expect(dictation.press() == .askPermission)
    #expect(dictation.phase == .asking)
    // Pressed again while the question is up: nothing.
    #expect(dictation.press() == .none)
    #expect(dictation.answered(allowed: true) == .start)
    dictation.began(in: "", selection: nil, at: t0)
    #expect(dictation.isListening)
    #expect(dictation.press() == .stop)
    #expect(dictation.phase == .stopping)
    #expect(shown(dictation.heard("fix the test", final: true, at: t0)) == "fix the test|")
    #expect(dictation.phase == .idle)
}

@Test func refusedSaysSoAndAsksAgainWhenPressed() {
    var dictation = Dictation()
    _ = dictation.press()
    #expect(dictation.answered(allowed: false) == .none)
    #expect(dictation.isRefused)
    #expect(dictation.showsButton)
    #expect(dictation.press() == .askPermission)
}

@Test func withoutARecognizerThereIsNoButton() {
    var dictation = Dictation()
    dictation.noRecognizer()
    #expect(!dictation.showsButton)
    #expect(dictation.press() == .none)
}

@Test func aRecognizerThatCantListenNowSaysSoUntilItCan() {
    var dictation = Dictation()
    _ = dictation.press()
    #expect(dictation.answered(allowed: true) == .start)
    dictation.cannotStart()
    #expect(dictation.isNotNow)
    #expect(dictation.showsButton)
    #expect(dictation.available(true) == .none)
    #expect(dictation.phase == .idle)
    // Lost while listening: it stops, and the button stays.
    _ = dictation.press()
    _ = dictation.answered(allowed: true)
    dictation.began(in: "", selection: nil, at: t0)
    #expect(dictation.available(false) == .stop)
    #expect(dictation.phase == .stopping)
    #expect(dictation.showsButton)
    // Idle, it only matters on the next press.
    var idle = Dictation()
    #expect(idle.available(false) == .none)
    #expect(idle.phase == .idle)
}

@Test func anAnswerAfterTheBoxWentAwayStartsNothing() {
    var dictation = Dictation()
    _ = dictation.press()
    dictation.ended()
    #expect(dictation.answered(allowed: true) == .none)
    #expect(dictation.phase == .idle)
}

@Test func partialWordsReplaceEachOtherAtTheCaret() {
    var dictation = Dictation()
    _ = dictation.press()
    _ = dictation.answered(allowed: true)
    let text = "@Rusa please"
    let caret = text.index(text.startIndex, offsetBy: 5)
    dictation.began(in: text, selection: caret..<caret, at: t0)
    #expect(shown(dictation.heard("fix", final: false, at: t0)) == "@Rusa fix| please")
    #expect(shown(dictation.heard("fix the test", final: false, at: t0)) == "@Rusa fix the test| please")
    #expect(shown(dictation.heard("fix the tests", final: true, at: t0)) == "@Rusa fix the tests| please")
    // Done: what comes after has no place.
    #expect(dictation.heard("more", final: false, at: t0) == nil)
}

@Test func wordsReplaceTheSelectionAndMindPunctuation() {
    var dictation = Dictation()
    _ = dictation.press()
    _ = dictation.answered(allowed: true)
    let text = "Ask Dato."
    let dato = text.range(of: "Dato")!
    dictation.began(in: text, selection: dato, at: t0)
    #expect(shown(dictation.heard(" Rusa ", final: false, at: t0)) == "Ask Rusa|.")
    // Nothing heard yet: the box as it was around the caret.
    #expect(shown(Dictation.insert("", between: "a ", and: "b")) == "a |b")
    #expect(shown(Dictation.insert("hi", between: "", and: "")) == "hi|")
}

@Test func aPauseOrTheLongestStopsIt() {
    var dictation = Dictation()
    _ = dictation.press()
    _ = dictation.answered(allowed: true)
    dictation.began(in: "", selection: nil, at: t0)
    // Before the first words it waits a little longer than a pause.
    #expect(dictation.tick(at: t0 + Dictation.silence) == .none)
    _ = dictation.heard("one", final: false, at: t0 + 3)
    #expect(dictation.tick(at: t0 + 4) == .none)
    #expect(dictation.tick(at: t0 + 3 + Dictation.silence) == .stop)
    #expect(dictation.phase == .stopping)

    var long = Dictation()
    _ = long.press()
    _ = long.answered(allowed: true)
    long.began(in: "", selection: nil, at: t0)
    var at = t0
    while at < t0 + Dictation.longest - 1 {
        at += 1
        _ = long.heard("words", final: false, at: at)
        #expect(long.tick(at: at) == .none)
    }
    #expect(long.tick(at: t0 + Dictation.longest) == .stop)
}

@Test func endingKeepsTheWordsAndGoesBackToIdle() {
    var dictation = Dictation()
    _ = dictation.press()
    _ = dictation.answered(allowed: true)
    dictation.began(in: "", selection: nil, at: t0)
    _ = dictation.heard("half a", final: false, at: t0)
    dictation.ended()
    #expect(dictation.phase == .idle)
    #expect(dictation.tick(at: t0 + 100) == .none)
}
