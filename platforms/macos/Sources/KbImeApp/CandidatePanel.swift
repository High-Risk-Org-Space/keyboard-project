import AppKit
import CKbFfi

/// Visual design constants adhering to AGENTS.md:
/// - Signature color `#99aebb` (RGB: 153, 174, 187)
/// - Minimum desktop font size: 14pt
public enum CandidateTheme {
    public static let accentRed: CGFloat = 153.0 / 255.0
    public static let accentGreen: CGFloat = 174.0 / 255.0
    public static let accentBlue: CGFloat = 187.0 / 255.0

    public static let accentColor = NSColor(
        srgbRed: accentRed,
        green: accentGreen,
        blue: accentBlue,
        alpha: 1.0
    )

    public static let accentFill = NSColor(
        srgbRed: accentRed,
        green: accentGreen,
        blue: accentBlue,
        alpha: 0.28
    )

    public static let minimumFontSize: CGFloat = 14.0
    public static let candidateFontSize: CGFloat = 15.0
    public static let preeditFontSize: CGFloat = 14.0
}

/// Non-activating floating AppKit panel displaying preedit, mode badge, and candidates.
public final class CandidatePanel: NSPanel {
    public var onSelectCandidate: ((Int) -> Void)?

    private let containerView = NSVisualEffectView()
    private let outerStack = NSStackView()
    private let headerRow = NSStackView()
    private let preeditLabel = NSTextField(labelWithString: "")
    private let modeBadge = NSTextField(labelWithString: "中")
    private let candidateRow = NSStackView()

    public init() {
        super.init(
            contentRect: NSRect(x: 0, y: 0, width: 320, height: 64),
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: false
        )
        isFloatingPanel = true
        level = .popUpMenu
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        backgroundColor = .clear
        isOpaque = false
        hasShadow = true

        setupViews()
    }

    private func setupViews() {
        containerView.material = .popover
        containerView.state = .active
        containerView.wantsLayer = true
        containerView.layer?.cornerRadius = 8
        containerView.layer?.borderWidth = 1.5
        containerView.layer?.borderColor = CandidateTheme.accentColor.cgColor

        outerStack.orientation = .vertical
        outerStack.alignment = .leading
        outerStack.spacing = 6
        outerStack.edgeInsets = NSEdgeInsets(top: 8, left: 10, bottom: 8, right: 10)
        outerStack.translatesAutoresizingMaskIntoConstraints = false

        preeditLabel.font = NSFont.systemFont(ofSize: CandidateTheme.preeditFontSize, weight: .medium)
        preeditLabel.textColor = .labelColor
        preeditLabel.lineBreakMode = .byTruncatingHead

        modeBadge.font = NSFont.systemFont(ofSize: CandidateTheme.minimumFontSize, weight: .semibold)
        modeBadge.textColor = CandidateTheme.accentColor
        modeBadge.alignment = .center

        headerRow.orientation = .horizontal
        headerRow.spacing = 10
        headerRow.addArrangedSubview(preeditLabel)
        headerRow.addArrangedSubview(modeBadge)

        candidateRow.orientation = .horizontal
        candidateRow.spacing = 6
        candidateRow.alignment = .centerY

        outerStack.addArrangedSubview(headerRow)
        outerStack.addArrangedSubview(candidateRow)
        containerView.addSubview(outerStack)

        NSLayoutConstraint.activate([
            outerStack.topAnchor.constraint(equalTo: containerView.topAnchor),
            outerStack.leadingAnchor.constraint(equalTo: containerView.leadingAnchor),
            outerStack.trailingAnchor.constraint(equalTo: containerView.trailingAnchor),
            outerStack.bottomAnchor.constraint(equalTo: containerView.bottomAnchor),
        ])

        contentView = containerView
    }

    public func update(result: EngineResult, caretRect: NSRect) {
        let hasPreedit = !(result.preeditText ?? "").isEmpty
        let hasCandidates = !result.candidates.isEmpty

        guard hasPreedit || hasCandidates else {
            orderOut(nil)
            return
        }

        preeditLabel.stringValue = result.preeditText ?? ""
        modeBadge.stringValue = (result.mode == KB_MODE_ZH) ? "中" : "EN"

        candidateRow.arrangedSubviews.forEach {
            candidateRow.removeArrangedSubview($0)
            $0.removeFromSuperview()
        }

        for (idx, cand) in result.candidates.enumerated() {
            let isSelected = (idx == result.highlightedIndex)
            let button = CandidateButton(
                index: idx,
                text: "\(idx + 1). \(cand.text)",
                highlighted: isSelected
            ) { [weak self] selectedIdx in
                self?.onSelectCandidate?(selectedIdx)
            }
            candidateRow.addArrangedSubview(button)
        }

        outerStack.layoutSubtreeIfNeeded()
        let fitting = outerStack.fittingSize
        let size = NSSize(width: max(fitting.width, 160), height: max(fitting.height, 44))
        let origin = clampedOrigin(for: size, caretRect: caretRect)
        setFrame(NSRect(origin: origin, size: size), display: true)
        orderFront(nil)
    }

    private func clampedOrigin(for panelSize: NSSize, caretRect: NSRect) -> NSPoint {
        let screen = NSScreen.screens.first(where: { $0.frame.contains(caretRect.origin) })
            ?? NSScreen.main
        let visible = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)

        var x = caretRect.origin.x
        var y = caretRect.origin.y - panelSize.height - 6

        if x + panelSize.width > visible.maxX {
            x = visible.maxX - panelSize.width - 8
        }
        if x < visible.minX {
            x = visible.minX + 8
        }
        if y < visible.minY {
            y = caretRect.maxY + 6
        }
        return NSPoint(x: x, y: y)
    }
}

private final class CandidateButton: NSButton {
    private let index: Int
    private let onClick: (Int) -> Void

    init(index: Int, text: String, highlighted: Bool, onClick: @escaping (Int) -> Void) {
        self.index = index
        self.onClick = onClick
        super.init(frame: .zero)

        title = text
        isBordered = false
        bezelStyle = .inline
        font = NSFont.systemFont(
            ofSize: CandidateTheme.candidateFontSize,
            weight: highlighted ? .semibold : .regular
        )
        contentTintColor = .labelColor
        wantsLayer = true
        layer?.cornerRadius = 5
        if highlighted {
            layer?.backgroundColor = CandidateTheme.accentFill.cgColor
            layer?.borderWidth = 1.0
            layer?.borderColor = CandidateTheme.accentColor.cgColor
        } else {
            layer?.backgroundColor = NSColor.clear.cgColor
        }

        target = self
        action = #selector(handlePress)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    @objc private func handlePress() {
        onClick(index)
    }
}
