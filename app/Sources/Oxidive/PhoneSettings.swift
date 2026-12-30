import CoreImage.CIFilterBuiltins
import Gateway
import OxidiveLink
import SwiftUI

/// Settings > iPhone.
struct PhoneSettings: View {
    @ObservedObject var link = PhoneLink.shared
    @AppStorage(PhoneLink.Setting.on) private var on = false
    @AppStorage(PhoneLink.Setting.home) private var home = true
    @AppStorage(PhoneLink.Setting.away) private var away = true
    @AppStorage(PhoneLink.Setting.control) private var control = true
    @AppStorage(PhoneLink.Setting.awake) private var awake = false
    @AppStorage(PhoneLink.Setting.thumbs) private var thumbs = false
    @AppStorage(PhoneLink.Setting.video) private var video = false
    @State var code: (link: PairingLink, until: Date)?

    var body: some View {
        Section(L("iPhone")) {
            Toggle(L("Let the Oxidive iPhone app connect to this Mac"), isOn: $on)
                .onChange(of: on) { _, _ in code = nil; link.apply() }
            Text(L("The Oxidive iPhone app is not available to everyone yet. Without it there is nothing to connect, so leave this off."))
                .font(.caption).foregroundStyle(.secondary)
            Text(L("Your phone talks straight to this Mac over an encrypted link. Keys and settings stay here."))
                .font(.caption).foregroundStyle(.secondary)
            if on, let p = link.problem { Label(p, systemImage: "exclamationmark.triangle").foregroundStyle(.orange) }
        }
        if on {
            if link.held {
                Section {
                    HStack {
                        Text(L("You stopped the screen twice, so iPhones do not see it."))
                        Spacer()
                        Button(L("Let iPhones see the screen again…")) { link.askToShow() }
                    }
                }
            }
            Section(L("Connect an iPhone")) { pairing }
            Section(L("Connected iPhones")) {
                if let f = link.notRemoved { Label(f, systemImage: "exclamationmark.triangle").foregroundStyle(.orange) }
                if link.phones.isEmpty { Text(L("None yet.")).foregroundStyle(.secondary) }
                ForEach(link.phones, id: \.id) { p in
                    HStack {
                        Image(systemName: "iphone")
                        VStack(alignment: .leading, spacing: 1) {
                            Text(p.name)
                            Text(link.here.contains(p.id) ? L("Connected now") : String(format: L("Added %@"), p.paired.formatted(Date.FormatStyle(date: .abbreviated, time: .shortened, locale: Lang.locale))))
                                .font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Button(L("Remove")) { link.revoke(p) }
                            .accessibilityLabel("\(L("Remove")) \(p.name)")
                    }
                }
                if let who = link.controlling {
                    HStack {
                        Text(String(format: L("%@ is using this Mac's mouse and keyboard."), who))
                        Spacer()
                        Button(L("Take back control")) { link.endControl() }
                    }
                }
            }
            Section(L("What phones may do")) {
                Toggle(L("Use the mouse and keyboard of this Mac"), isOn: $control).onChange(of: control) { _, _ in link.refresh() }
                Text(L("Tasks from a phone always ask before they send, delete, pay or give permission, whatever is set for this Mac."))
                    .font(.caption).foregroundStyle(.secondary)
            }
            Section(L("Where from")) {
                Toggle(L("The network this Mac is on"), isOn: $home).onChange(of: home) { _, _ in link.apply() }
                Toggle(L("Tailscale, away from home"), isOn: $away).onChange(of: away) { _, _ in link.apply() }
                Toggle(L("Keep this Mac awake while it is plugged in"), isOn: $awake).onChange(of: awake) { _, _ in link.apply() }
            }
            Section(L("Picture")) {
                Toggle(L("Keep a small picture of how each task ended"), isOn: $thumbs).onChange(of: thumbs) { _, _ in link.apply() }
                Text(L("A picture of the window is kept on this Mac and may show private content. Turning this off deletes them all."))
                    .font(.caption).foregroundStyle(.secondary)
                Toggle(L("Send the screen as video (being tried out)"), isOn: $video).onChange(of: video) { _, _ in link.apply() }
                Text(L("Moves more smoothly. Turn it off if the picture on the iPhone breaks up."))
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
    }

    @ViewBuilder private var pairing: some View {
        if let c = code {
            TimelineView(.periodic(from: .now, by: 1)) { t in
                let left = Int(c.until.timeIntervalSince(t.date).rounded(.up))
                HStack(alignment: .top, spacing: 16) {
                    if left > 0, let q = Self.qr(c.link.url.absoluteString) {
                        Image(nsImage: q).interpolation(.none).resizable().frame(width: 176, height: 176)
                            .accessibilityLabel(L("Pairing code"))
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        if left > 0 {
                            Text(L("Open Oxidive on the iPhone and scan this code."))
                            Text(String(format: L("Good for %d s, once."), left)).foregroundStyle(.secondary).monospacedDigit()
                        } else {
                            Text(L("This code is no longer good."))
                        }
                        Button(L("New code")) { make() }
                    }
                }
                if PhoneLink.unreached(codeSince: c.until.addingTimeInterval(-PairingLink.lifetime), reached: link.reached, now: t.date) { Self.help }
            }
            .onChange(of: link.phones.count) { _, _ in code = nil }
        } else {
            Button(L("Show the pairing code")) { make() }.disabled(link.addresses.isEmpty)
        }
    }

    /// The likely causes, most likely first. The Mac only listens, which
    /// needs no Local Network permission, so none is asked for here.
    static let causes = [
        "On the iPhone: Settings > Privacy & Security > Local Network must be on for Oxidive.",
        "Both must be on the same Wi-Fi, or both connected to Tailscale.",
        "This Mac's firewall must not block Oxidive.",
    ]
    static var help: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(L("iPhone not connecting?")).bold()
            ForEach(Array(causes.enumerated()), id: \.offset) { i, c in
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text("\(i + 1).").monospacedDigit()
                    Text(L(c)).fixedSize(horizontal: false, vertical: true)
                }
                .font(.callout).foregroundStyle(.secondary).accessibilityElement(children: .combine)
            }
        }
        .padding(.top, 8)
    }

    private func make() { code = link.pairingLink().map { ($0, Date().addingTimeInterval(PairingLink.lifetime)) } }

    static func qr(_ text: String) -> NSImage? {
        let f = CIFilter.qrCodeGenerator()
        f.message = Data(text.utf8)
        f.correctionLevel = "M"
        guard let o = f.outputImage, let c = CIContext().createCGImage(o, from: o.extent) else { return nil }
        // The white edge is part of the code.
        let n = c.width + 8
        guard let g = CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0) else { return nil }
        g.setFillColor(gray: 1, alpha: 1)
        g.fill(CGRect(x: 0, y: 0, width: n, height: n))
        g.draw(c, in: CGRect(x: 4, y: 4, width: c.width, height: c.height))
        return g.makeImage().map { NSImage(cgImage: $0, size: NSSize(width: n, height: n)) }
    }
}

/// The same six digits on both screens, or somebody else is in between.
struct PhoneQuestion: View {
    @ObservedObject var link: PhoneLink

    var body: some View {
        if let a = link.asking, a.digits == nil { show } else { pair }
    }

    private var show: some View {
        VStack(spacing: 14) {
            Image(systemName: "iphone").font(.system(size: 28)).foregroundStyle(.secondary)
            Text(L("Let iPhones see this Mac's screen again?")).font(.headline).multilineTextAlignment(.center)
            Text(L("It was stopped twice here. Connected iPhones that show the screen get it back at once.")).font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.center)
            HStack {
                Button(L("Keep it off")) { link.settle(false) }.keyboardShortcut(.cancelAction)
                Button(L("Let them see it")) { link.approve() }
            }
        }
        .padding(20).frame(width: 380)
    }

    private var pair: some View {
        VStack(spacing: 14) {
            Image(systemName: "iphone").font(.system(size: 28)).foregroundStyle(.secondary)
            Text(String(format: L("%@ wants to connect"), link.asking?.name ?? "")).font(.headline).multilineTextAlignment(.center)
            Text(link.asking?.digits ?? "").font(.system(size: 34, weight: .semibold, design: .rounded)).monospacedDigit()
            Text(L("Does the iPhone show the same number? If not, do not connect.")).font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.center)
            HStack {
                // Neither is the default: Return must not let a phone in.
                Button(L("Do not connect")) { link.settle(false) }.keyboardShortcut(.cancelAction)
                Button(L("Same number, connect")) { link.approve() }
            }
        }
        .padding(20).frame(width: 380)
    }
}
