import Testing
@testable import AIUsageHUDCore

private let work = Rect(x: 0, y: 0, w: 1920, h: 1032)

@Test func defaultPositionIsRightTopWithTheConfiguredOffset() {
    let main = Screen(key: "a", work: work, primary: true)
    let a = Placement.anchorOn(main, nil, 120)
    #expect(Placement.panelRect(a, (224, 140)) == Rect(x: 1920 - 14 - 224, y: 120, w: 224, h: 140))
    let hi = Screen(key: "b", work: work, unit: 1.5, primary: true)
    let size = Placement.sizePx(224, 140, 1.5)
    #expect(size == (336, 210))
    let r = Placement.shown(Placement.anchorOn(hi, nil, 120), size, hi.work)
    #expect((r.x, r.y) == (1920 - 21 - 336, 180))
    let left = Screen(key: "c", work: Rect(x: -2560, y: -200, w: 2560, h: 1400), unit: 1.25, primary: false)
    let small = Placement.sizePx(224, 140, 1.25)
    let l = Placement.shown(Placement.anchorOn(left, nil, 92), small, left.work)
    #expect((l.x, l.y) == (-18 - 280, -200 + 115))
}

@Test func hoverGrowsDownOrUpWithoutMovingThePanel() {
    for unit in [1.0, 1.25, 1.5, 2.0] {
        let band = Placement.bandPx(unit)
        let size = Placement.sizePx(224, 151, unit)
        let top = Placement.panelRect(Anchor(right: 1906, top: 92), size)
        #expect(Placement.hoverSide(top, band, work) == .below)
        let grown = Placement.windowRect(top, (.below, band))
        #expect((grown.x, grown.y, grown.w) == (top.x, top.y, top.w))
        #expect(grown.h == top.h + band)
        #expect(Placement.panelOf(grown, (.below, band)) == top)

        let low = Placement.panelRect(Anchor(right: 1906, top: 1032 - size.h - band + 1), size)
        #expect(Placement.hoverSide(low, band, work) == .above)
        let up = Placement.windowRect(low, (.above, band))
        #expect(up.y == low.y - band && up.h == low.h + band)
        #expect(up.right == low.right)
        #expect(Placement.panelOf(up, (.above, band)) == low)
        #expect(Placement.windowRect(low, nil) == low)
        #expect(Placement.anchorOf(low).right == 1906)
    }
    let fits = Placement.panelRect(Anchor(right: 500, top: 0), (224, 1008))
    #expect(Placement.hoverSide(fits, 24, work) == .below)
}

@Test func rightTopCornerStaysPutAcrossLayouts() {
    let screen = Screen(key: "a", work: work, primary: true)
    let anchor = Placement.anchorOn(screen, Offset(right: 40, top: 200), 112)
    let sizes: [(Int, Int)] = [(264, 128), (264, 194), (264, 272), (183, 28), (264, 128)]
    for size in sizes {
        let panel = Placement.shown(anchor, size, work)
        #expect(Placement.anchorOf(panel) == anchor)
        for side in [Side.below, .above] {
            let win = Placement.windowRect(panel, (side, 24))
            #expect(win.right == anchor.right)
            #expect(Placement.panelOf(win, (side, 24)) == panel)
        }
    }
}

@Test func dragKeepsThePressedPointUnderTheCursor() {
    let grab = (100.0, 10.0)
    #expect(Placement.dragOrigin((3000, 500), grab, 1.5) == (2850, 485))
    #expect(Placement.dragOrigin((1500, 500), grab, 1) == (1400, 490))
    #expect(Placement.dragOrigin((-300, 40), grab, 1.25) == (-425, 28))
}

@Test func offsetsRoundTripPerMonitorAndClampOnChange() {
    let wide = Screen(key: "wide", work: Rect(x: 1920, y: 0, w: 3840, h: 2100), unit: 2, primary: false)
    let size = Placement.sizePx(224, 140, 2)
    let panel = Rect(x: 4000, y: 300, w: size.w, h: size.h)
    let saved = Placement.offsetOf(panel, wide)
    #expect(saved == Offset(right: 656, top: 150))
    #expect(Placement.anchorOn(wide, saved, 120) == Placement.anchorOf(panel))
    var shrunk = wide
    shrunk.work.w = 1600
    let moved = Placement.shown(Placement.anchorOn(shrunk, saved, 120), size, shrunk.work)
    #expect(Placement.clampInto(moved, shrunk.work) == moved)
    #expect(moved.x == 1920)
    var rescaled = wide
    rescaled.unit = 1
    rescaled.work = Rect(x: 1920, y: 0, w: 1920, h: 1050)
    let back = Placement.shown(Placement.anchorOn(rescaled, saved, 120), Placement.sizePx(224, 140), rescaled.work)
    #expect((back.x, back.y) == (1920 + 1920 - 656 - 224, 150))
}

@Test func growingContentStaysOnScreenAndShrinkingReturnsHome() {
    let s = Screen(key: "a", work: work, primary: true)
    let small = (w: 264, h: 116)
    let tall = (w: 264, h: 163)
    let dropped = Rect(x: 1200, y: 1032 - small.h, w: small.w, h: small.h)
    let home = Placement.anchorOf(dropped)
    let saved = Placement.offsetOf(dropped, s)
    let steps = [small, tall, small].map { Placement.shown(home, $0, work) }
    for r in steps { #expect(Placement.clampInto(r, work) == r) }
    #expect(steps[0] == dropped)
    #expect(steps[1].y == 1032 - tall.h && steps[1].x == dropped.x)
    #expect(steps[2] == dropped)
    let up = Placement.windowRect(steps[1], (Placement.hoverSide(steps[1], 24, work), 24))
    #expect(Placement.clampInto(up, work) == up)
    #expect(Placement.anchorOn(s, saved, 120) == home)
}

@Test func restorePrefersTheLastMonitorThenThePrimary() {
    let a = Screen(key: "A", work: work, primary: true)
    let b = Screen(key: "B", work: Rect(x: 1920, y: 0, w: 2560, h: 1400), primary: false)
    let positions = ["B": Offset(right: 40, top: 60)]
    let both = [a, b]
    #expect(Placement.restore(both, positions, "B").map { [$0.index] } == [1])
    #expect(Placement.restore(both, positions, "B")?.offset == Offset(right: 40, top: 60))
    let unplugged = Placement.restore([a], positions, "B")
    #expect(unplugged?.index == 0 && unplugged?.offset == nil)
    let replugged = Placement.restore([b, a], positions, "B")
    #expect(replugged?.index == 0 && replugged?.offset == Offset(right: 40, top: 60))
    var more = positions
    more["A"] = Offset(right: 10, top: 20)
    let gone = Placement.restore(both, more, "gone")
    #expect(gone?.index == 0 && gone?.offset == Offset(right: 10, top: 20))
    var noPrimary = b
    noPrimary.primary = false
    #expect(Placement.restore([noPrimary], positions, nil)?.offset == Offset(right: 40, top: 60))
    #expect(Placement.restore([], positions, "B") == nil)
}

@Test func monitorKeysFallBackWhenMissingOrDuplicated() {
    let fb = { (n: String) in Placement.fallbackKey(n, (1512, 982.4), (0, 25)) }
    #expect(fb("Monitor #1") == "Monitor #1|1512x982|0,25")
    let raw: [(id: String?, fallback: String)] = [
        ("path-1", fb("one")), ("dup", fb("two")), ("dup", fb("three")), (nil, fb("four")), ("", fb("five")),
    ]
    #expect(Placement.monitorKeys(raw) == ["path-1", fb("two"), fb("three"), fb("four"), fb("five")])
}

@Test func clampsIntoWorkAreaAndPicksTheBestMonitor() {
    #expect(Placement.clampInto(Rect(x: 1900, y: -40, w: 224, h: 140), work) == Rect(x: 1696, y: 0, w: 224, h: 140))
    let huge = Placement.clampInto(Rect(x: 50, y: 50, w: 3000, h: 2000), work)
    #expect((huge.x, huge.y) == (0, 0))
    let inside = Rect(x: 100, y: 100, w: 224, h: 140)
    #expect(Placement.clampInto(inside, work) == inside)
    #expect(inside.contains(100, 239.5) && !inside.contains(324, 120))
    let left = Rect(x: -1920, y: 0, w: 1920, h: 1040)
    #expect(Placement.bestArea(Rect(x: -200, y: 10, w: 224, h: 100), [work, left]) == 1)
    #expect(Placement.bestArea(Rect(x: 5000, y: 5000, w: 224, h: 100), [work, left]) == nil)
    #expect(Placement.bestArea(Rect(x: 0, y: 0, w: 10, h: 10), []) == nil)
    let tie = Rect(x: -5, y: 0, w: 10, h: 10)
    #expect(Placement.bestArea(tie, [work, left]) == 0)
}

private func at(_ x: Int, _ y: Int) -> Rect { Rect(x: x, y: y, w: 264, h: 140) }

private func snapped(_ rect: Rect, _ screens: [Screen], _ topOffset: Double) -> [Int] {
    let r = Placement.snapPanel(rect, screens, topOffset)
    #expect(r.w == rect.w && r.h == rect.h)
    return [r.x, r.y]
}

@Test func snapSticksToEveryEdgeWithinTwelvePoints() {
    let s = [Screen(key: "a", work: work, primary: true)]
    let (right, bottom) = (1920 - 264, 1032 - 140)
    #expect(snapped(at(12, 500), s, 112) == [0, 500])
    #expect(snapped(at(-12, 500), s, 112) == [0, 500])
    #expect(snapped(at(13, 500), s, 112) == [13, 500])
    #expect(snapped(at(-13, 500), s, 112) == [-13, 500])
    #expect(snapped(at(right - 12, 500), s, 112) == [right, 500])
    #expect(snapped(at(right + 12, 500), s, 112) == [right, 500])
    #expect(snapped(at(right - 13, 500), s, 112) == [right - 13, 500])
    #expect(snapped(at(500, 12), s, 112) == [500, 0])
    #expect(snapped(at(500, 13), s, 112) == [500, 13])
    #expect(snapped(at(500, bottom - 12), s, 112) == [500, bottom])
    #expect(snapped(at(500, bottom + 12), s, 112) == [500, bottom])
    #expect(snapped(at(500, bottom - 13), s, 112) == [500, bottom - 13])
    #expect(snapped(at(5, bottom - 5), s, 112) == [0, bottom])
    #expect(snapped(at(right - 14, 500), s, 112) == [right - 14, 500])
}

@Test func snapUsesTheConfiguredTopOffsetAndTheNearestLine() {
    let s = [Screen(key: "a", work: work, primary: true)]
    #expect(snapped(at(500, 100), s, 112) == [500, 112])
    #expect(snapped(at(500, 124), s, 112) == [500, 112])
    #expect(snapped(at(500, 125), s, 112) == [500, 125])
    #expect(snapped(at(500, 195), s, 200) == [500, 200])
    #expect(snapped(at(500, 112), s, 200) == [500, 112])
    #expect(snapped(at(500, 4), s, 10) == [500, 0])
    #expect(snapped(at(500, 7), s, 10) == [500, 10])
}

@Test func snapScalesWithDpiOnNegativeAndMultipleMonitors() {
    let left = Rect(x: -2560, y: -200, w: 2560, h: 1400)
    let screens = [
        Screen(key: "main", work: work, primary: true),
        Screen(key: "left", work: left, unit: 1.5, primary: false),
    ]
    #expect(snapped(at(-2560 + 18, 500), screens, 120) == [-2560, 500])
    #expect(snapped(at(-2560 + 19, 500), screens, 120) == [-2541, 500])
    #expect(snapped(at(-264 - 18, 500), screens, 120) == [-264, 500])
    #expect(snapped(at(-1500, -200 + 17), screens, 120) == [-1500, -200])
    #expect(snapped(at(-1500, -200 + 197), screens, 120) == [-1500, -20])
    #expect(snapped(at(10, 500), screens, 120) == [0, 500])
    #expect(snapped(at(16, 500), screens, 120) == [16, 500])
    #expect(snapped(at(9000, 9000), screens, 120) == [9000, 9000])
    #expect(snapped(at(5, 5), [], 120) == [5, 5])
}

@Test func snapMeasuresThePanelAndLeavesTheToolbarBandOut() {
    let s = [Screen(key: "a", work: work, primary: true)]
    let below = Placement.windowRect(at(500, 1032 - 140 - 6), (.below, 24))
    let out = Placement.snapWindow(below, (.below, 24), s, 112)
    #expect(out == Placement.windowRect(at(500, 1032 - 140), (.below, 24)))
    let above = Placement.windowRect(at(500, 6), (.above, 24))
    let up = Placement.snapWindow(above, (.above, 24), s, 112)
    #expect(up.y == -24 && up.h == 164)
    let nearBand = Placement.windowRect(at(500, 30), (.above, 24))
    #expect(Placement.snapWindow(nearBand, (.above, 24), s, 112) == nearBand)
    #expect(Placement.snapWindow(at(5, 500), nil, s, 112) == at(0, 500))
}
