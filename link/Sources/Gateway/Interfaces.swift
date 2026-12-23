import Foundation
import OxidiveLink

public enum Interfaces {
    /// IPv4 addresses of this Mac by interface name.
    public static func ipv4() -> [(name: String, ip: String)] {
        var head: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&head) == 0 else { return [] }
        defer { freeifaddrs(head) }
        return sequence(first: head, next: { $0?.pointee.ifa_next }).compactMap { p in
            guard let i = p?.pointee, let sa = i.ifa_addr, sa.pointee.sa_family == UInt8(AF_INET), i.ifa_flags & UInt32(IFF_UP) != 0 else { return nil }
            var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
            guard getnameinfo(sa, socklen_t(sa.pointee.sa_len), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST) == 0 else { return nil }
            return (String(cString: i.ifa_name), String(cString: host))
        }
    }

    /// Tailscale's interface is a utun with an address in its own range.
    public static func isTailscale(_ ip: String) -> Bool { Address(host: ip, port: 1).isTailscale }

    /// Wi-Fi and cable: where the phones at home are.
    public static func home() -> [String] { ipv4().filter { $0.name.hasPrefix("en") && !$0.ip.hasPrefix("169.254.") }.map(\.ip) }

    /// `name`: an interface (en0, lo0), "tailscale", or one of this Mac's own addresses.
    public static func resolve(_ name: String) -> String? {
        let all = ipv4()
        if name == "tailscale" { return all.first { $0.name.hasPrefix("utun") && isTailscale($0.ip) }?.ip }
        return all.first { $0.name == name || $0.ip == name }?.ip
    }
}
