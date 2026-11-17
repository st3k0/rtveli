import Foundation

// Agents' avatars: a shape in a colour, with two eyes. The same shapes and colours as the
// desktop app (`ui/avatar.rs`) and the web client (`SHAPES`, `SWATCHES`, `lookForId` in
// `app.js`), so an agent looks the same everywhere: change all three together.

public enum Avatar {
    /// One piece of a shape, in a 24 by 24 box.
    public enum Part: Equatable, Sendable {
        case circle(cx: Double, cy: Double, r: Double)
        case rect(x: Double, y: Double, width: Double, height: Double, radius: Double)
        case ellipse(cx: Double, cy: Double, rx: Double, ry: Double)
        /// A filled outline, thickened by `stroke` with round joins, which rounds its corners.
        case path([Step], stroke: Double)
    }

    public enum Step: Equatable, Sendable {
        case move(Double, Double)
        case line(Double, Double)
        case curve(c1x: Double, c1y: Double, c2x: Double, c2y: Double, x: Double, y: Double)
        /// Part of a circle, from one angle to another in degrees, clockwise as seen on screen.
        case arc(cx: Double, cy: Double, r: Double, from: Double, to: Double)
        case close
    }

    /// The side of the box shapes are drawn in.
    public static let box = 24.0

    public static let shapeOrder = [
        "round", "square", "triangle", "flower", "hexagon", "pebble", "gem", "pill", "diamond", "cloud", "shield",
        "drop",
    ]

    public static let swatchOrder = [
        "violet", "red", "orange", "amber", "lime", "green", "teal", "sky", "blue", "navy", "indigo", "purple",
        "magenta", "pink", "wine", "brown", "sand", "gray",
    ]

    /// A shape's parts; an unknown name draws round.
    public static func parts(shape: String) -> [Part] {
        switch shape {
        case "square": [.rect(x: 1.5, y: 1.5, width: 21, height: 21, radius: 6.5)]
        case "triangle": [.path([.move(12, 3.5), .line(21.5, 20), .line(2.5, 20), .close], stroke: 4)]
        case "flower":
            [(7.5, 7.5), (16.5, 7.5), (7.5, 16.5), (16.5, 16.5)].map { .circle(cx: $0.0, cy: $0.1, r: 5.8) }
                + [.circle(cx: 12, cy: 12, r: 6)]
        case "hexagon":
            [
                .path(
                    [
                        .move(12, 2.5), .line(20.5, 7.25), .line(20.5, 16.75), .line(12, 21.5), .line(3.5, 16.75),
                        .line(3.5, 7.25), .close,
                    ], stroke: 3)
            ]
        case "pebble": [.ellipse(cx: 12, cy: 13, rx: 11, ry: 9.5)]
        case "gem":
            [
                .path(
                    [.move(12, 2.5), .line(21.5, 9.4), .line(17.9, 20.5), .line(6.1, 20.5), .line(2.5, 9.4), .close],
                    stroke: 3)
            ]
        case "pill": [.rect(x: 0.5, y: 5.5, width: 23, height: 13, radius: 6.5)]
        case "diamond":
            [.path([.move(12, 2.5), .line(21.5, 12), .line(12, 21.5), .line(2.5, 12), .close], stroke: 3)]
        case "cloud":
            [
                .circle(cx: 7, cy: 14, r: 6.5), .circle(cx: 17, cy: 14, r: 6.5), .circle(cx: 12, cy: 9, r: 7),
                .rect(x: 7, y: 13, width: 10, height: 7.5, radius: 0),
            ]
        case "shield":
            [
                .path(
                    [
                        .move(12, 2.5), .line(20.5, 5.5), .line(20.5, 12),
                        .curve(c1x: 20.5, c1y: 16.6, c2x: 16.9, c2y: 20.2, x: 12, y: 21.5),
                        .curve(c1x: 7.1, c1y: 20.2, c2x: 3.5, c2y: 16.6, x: 3.5, y: 12), .line(3.5, 5.5), .close,
                    ], stroke: 2)
            ]
        case "drop":
            [
                .path(
                    [
                        .move(12, 1.5), .curve(c1x: 12, c1y: 1.5, c2x: 20.5, c2y: 9.8, x: 20.5, y: 15),
                        .arc(cx: 12, cy: 15, r: 8.5, from: 0, to: 180),
                        .curve(c1x: 3.5, c1y: 9.8, c2x: 12, c2y: 1.5, x: 12, y: 1.5), .close,
                    ], stroke: 0)
            ]
        default: [.circle(cx: 12, cy: 12, r: 11)]
        }
    }

    /// How far down a shape its eyes sit, as a part of its height.
    public static func eyeLine(shape: String) -> Double {
        switch shape {
        case "triangle", "drop": 0.62
        case "cloud", "pebble": 0.56
        case "gem": 0.55
        case "shield": 0.45
        default: 0.5
        }
    }

    /// A colour as OKLCH: lightness in percent, chroma, hue in degrees.
    public static func oklch(swatch: String) -> (l: Double, c: Double, h: Double) {
        switch swatch {
        case "red": (63, 0.24, 28)
        case "orange": (72, 0.17, 55)
        case "amber": (81, 0.16, 85)
        case "lime": (79, 0.2, 128)
        case "green": (73, 0.18, 155)
        case "teal": (69, 0.12, 182)
        case "sky": (77, 0.14, 230)
        case "blue": (64, 0.19, 255)
        case "navy": (45, 0.15, 265)
        case "indigo": (58, 0.23, 275)
        case "purple": (60, 0.25, 300)
        case "magenta": (65, 0.26, 340)
        case "pink": (77, 0.15, 355)
        case "wine": (48, 0.17, 12)
        case "brown": (52, 0.1, 55)
        case "sand": (85, 0.08, 80)
        case "gray": (70, 0, 0)
        default: (62, 0.22, 290)
        }
    }

    /// A swatch as sRGB, each part from 0 to 1.
    public static func color(swatch: String) -> RGB {
        let (l, c, h) = oklch(swatch: swatch)
        return RGB(oklchLightness: l, chroma: c, hue: h)
    }

    /// Whether the eyes are dark: on the palest colours white wouldn't show.
    public static func darkEyes(swatch: String) -> Bool {
        ["amber", "lime", "sand"].contains(swatch)
    }

    /// The colour of dark eyes.
    public static let darkEye = RGB(oklchLightness: 30, chroma: 0.02, hue: 80)

    /// The look of an agent that wasn't given one (or is no longer in the workspace), the same
    /// every time for the same id: Rtveli's `Look::for_id`.
    public static func look(forID id: Int64) -> Look {
        let n = Int(((id % 65536) + 65536) % 65536)
        return Look(shape: shapeOrder[n % shapeOrder.count], color: swatchOrder[(n * 5) % swatchOrder.count])
    }

    /// A person's colour, by their id: the web client's hues.
    public static func personColor(id: PersonID) -> RGB {
        let hues: [Double] = [255, 150, 45, 320, 285, 130, 15, 350]
        let seed = Int((id &* 7 &+ 3) % 8)
        return RGB(oklchLightness: 64, chroma: 0.17, hue: hues[(seed + 8) % 8])
    }

    /// The letter on a person's avatar: their name's first letter or digit.
    public static func initial(of name: String) -> String {
        name.first { $0.isLetter || $0.isNumber }.map { String($0).uppercased() } ?? "?"
    }
}

/// A colour in sRGB, each part from 0 to 1.
public struct RGB: Hashable, Sendable {
    public var red: Double
    public var green: Double
    public var blue: Double

    public init(red: Double, green: Double, blue: Double) {
        self.red = red
        self.green = green
        self.blue = blue
    }

    /// From OKLCH (lightness in percent, hue in degrees), clipped to what sRGB can show.
    public init(oklchLightness lightness: Double, chroma: Double, hue: Double) {
        let l = lightness / 100
        let a = chroma * cos(hue * .pi / 180)
        let b = chroma * sin(hue * .pi / 180)
        let l3 = pow(l + 0.3963377774 * a + 0.2158037573 * b, 3)
        let m3 = pow(l - 0.1055613458 * a - 0.0638541728 * b, 3)
        let s3 = pow(l - 0.0894841775 * a - 1.2914855480 * b, 3)
        func encode(_ linear: Double) -> Double {
            let v = min(max(linear, 0), 1)
            return v <= 0.0031308 ? 12.92 * v : 1.055 * pow(v, 1 / 2.4) - 0.055
        }
        red = encode(4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3)
        green = encode(-1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3)
        blue = encode(-0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3)
    }
}
