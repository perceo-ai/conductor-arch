/// How many character columns a block of monospaced text needs.
///
/// A lazy stack in a sideways-scrolling view measures only the rows it has
/// built, so a long line further down wraps at their width. Counting the
/// columns up front gives every row the width of the longest.
public enum CodeColumns {
    /// Past this a line wraps instead: a minified file is one enormous line.
    public static let limit = 1000
    private static let tabStop = 8

    public static func widest(in lines: some Sequence<String>) -> Int {
        min(lines.lazy.map(count).max() ?? 0, limit)
    }

    /// The columns one line takes. Anything outside ASCII counts as two, the
    /// widest a glyph gets: too much room is a little extra scrolling, too
    /// little wraps the line.
    static func count(_ line: String) -> Int {
        var columns = 0
        for scalar in line.unicodeScalars {
            if scalar == "\t" {
                columns += tabStop - columns % tabStop
            } else {
                columns += scalar.isASCII ? 1 : 2
            }
        }
        return columns
    }
}
