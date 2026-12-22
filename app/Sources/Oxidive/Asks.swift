import Foundation

/// Whether words heard by the open microphone ask a computer for something.
/// Used only for a quiet voice, which may be a television: until its words
/// ask, they stay on this Mac.
enum Asks {
    /// Where a request says what it wants: near its start ("bạn mở giúp…").
    static let start = 5
    /// So many words without a request in the first of them are talk.
    static let talk = 10

    static let words: Set<String> = [
        "oxidive", "mở", "cuộn", "kéo", "tìm", "viết", "gõ", "nhập", "bấm", "nhấn", "nhấp", "click", "gửi", "chơi", "đóng", "tắt", "bật", "chuyển", "tạo", "xóa", "xoá", "lưu", "chép", "dán", "đọc", "dịch", "tóm", "hoàn", "quay", "tải", "phóng", "thu", "dừng", "thôi", "tiếp", "nhảy", "lên", "xuống", "tới", "đến", "vào", "chọn", "điền", "đặt", "gọi", "phát", "tăng", "giảm", "tính", "xem", "kiểm", "sửa", "ẩn", "hiện", "slide", "tab", "trang", "hãy", "giúp", "nhanh", "chậm", "đừng", "hủy", "huỷ", "mấy", "gì", "nào", "sao",
        "open", "scroll", "find", "search", "write", "type", "press", "tap", "send", "play", "close", "turn", "switch", "create", "make", "delete", "remove", "save", "copy", "paste", "cut", "read", "translate", "summarize", "undo", "redo", "go", "back", "reload", "refresh", "zoom", "stop", "pause", "continue", "resume", "jump", "next", "previous", "select", "fill", "set", "call", "show", "hide", "check", "add", "put", "move", "rename", "download", "start", "launch", "quit", "email", "reply", "book", "buy", "order", "please", "what", "how", "which", "where", "who", "why", "when", "can", "faster", "slower", "cancel",
    ]

    private static func split(_ text: String) -> [String] {
        text.precomposedStringWithCanonicalMapping.lowercased().split { !$0.isLetter && !$0.isNumber }.map(String.init)
    }

    static func asks(_ text: String) -> Bool {
        let w = split(text)
        // A question, or a word said only to a helper, counts anywhere.
        return w.prefix(start).contains { words.contains($0) } || text.contains("?") || w.contains { ["oxidive", "giúp", "please"].contains($0) }
    }

    static func count(_ text: String) -> Int { split(text).count }

    static func isTalk(_ text: String) -> Bool { split(text).count >= talk && !asks(text) }
}
