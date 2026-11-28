import Foundation

enum MermaidDiagram {
    private struct Node {
        let id: String
        let label: String
        var shape: Shape = .box
    }

    private enum Shape { case box, rounded, diamond, terminal }

    private struct Edge {
        let from: String
        let to: String
        var label = ""
        var dashed = false
    }

    private struct Graph {
        var nodes: [Node] = []
        var edges: [Edge] = []

        mutating func add(_ node: Node) {
            if let index = nodes.firstIndex(where: { $0.id == node.id }) {
                if node.id != node.label || node.shape != .box { nodes[index] = node }
            } else {
                nodes.append(node)
            }
        }
    }

    private static let marker = """
        <defs><marker id="arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7"
        orient="auto-start-reverse"><path d="M 0 0 L 10 5 L 0 10 z" fill="var(--muted-foreground)"/></marker></defs>
        """

    static func svg(_ source: String) -> String? {
        let lines = source.split(whereSeparator: \.isNewline).map {
            $0.trimmingCharacters(in: .whitespacesAndNewlines)
        }.filter { !$0.isEmpty && !$0.hasPrefix("%%") }
        guard let header = lines.first, (2...100).contains(lines.count) else { return nil }
        let statements = lines.dropFirst()
        if header == "sequenceDiagram", let graph = sequence(statements) {
            return renderSequence(graph)
        }
        if ["stateDiagram", "stateDiagram-v2"].contains(header), let graph = state(statements) {
            return renderGraph(graph, direction: "TD")
        }
        let parts = header.split(whereSeparator: \.isWhitespace)
        guard parts.count == 2, ["flowchart", "graph"].contains(parts[0]),
              ["TD", "TB", "BT", "LR", "RL"].contains(parts[1]),
              let graph = flow(statements) else { return nil }
        return renderGraph(graph, direction: String(parts[1]))
    }

    private static func flow(_ lines: ArraySlice<String>) -> Graph? {
        let arrow = #/\s*(-->|-\.->)\s*(?:\|([^|]*)\|\s*)?/#
        var graph = Graph()
        for line in lines {
            let statement = line.hasSuffix(";") ? String(line.dropLast()) : line
            let links = statement.matches(of: arrow)
            var cursor = statement.startIndex
            var nodes: [Node] = []
            for link in links {
                guard let node = flowNode(statement[cursor..<link.range.lowerBound]) else { return nil }
                nodes.append(node)
                cursor = link.range.upperBound
            }
            guard let last = flowNode(statement[cursor...]) else { return nil }
            nodes.append(last)
            nodes.forEach { graph.add($0) }
            for (index, link) in links.enumerated() {
                graph.edges.append(Edge(
                    from: nodes[index].id, to: nodes[index + 1].id,
                    label: link.2.map(String.init) ?? "", dashed: link.1 == "-.->"))
            }
        }
        return graph
    }

    private static func flowNode(_ source: Substring) -> Node? {
        let node = #/^([A-Za-z0-9_][A-Za-z0-9_-]*)(?:\[([^\[\]]+)\]|\(([^()]+)\)|\{([^{}]+)\})?$/#
        let clean = source.trimmingCharacters(in: .whitespaces)
        guard let match = clean.wholeMatch(of: node) else { return nil }
        let shape: Shape = match.4 != nil ? .diamond : match.3 != nil ? .rounded : .box
        return Node(id: String(match.1), label: unquote(match.2 ?? match.3 ?? match.4 ?? match.1), shape: shape)
    }

    private static func state(_ lines: ArraySlice<String>) -> Graph? {
        let alias = #/^state\s+"([^"]+)"\s+as\s+([A-Za-z0-9_-]+)$/#
        let arrow = #/^(\[\*\]|[A-Za-z0-9_-]+)\s*-->\s*(\[\*\]|[A-Za-z0-9_-]+)(?:\s*:\s*(.+))?$/#
        var graph = Graph()
        for line in lines {
            if let item = line.wholeMatch(of: alias) {
                graph.add(Node(id: String(item.2), label: String(item.1), shape: .rounded))
                continue
            }
            guard let item = line.wholeMatch(of: arrow) else { return nil }
            let from = item.1 == "[*]" ? Node(id: "[start]", label: "Start", shape: .terminal)
                : Node(id: String(item.1), label: String(item.1))
            let to = item.2 == "[*]" ? Node(id: "[end]", label: "End", shape: .terminal)
                : Node(id: String(item.2), label: String(item.2))
            graph.add(from)
            graph.add(to)
            graph.edges.append(Edge(from: from.id, to: to.id, label: item.3.map(String.init) ?? ""))
        }
        return graph
    }

    private static func sequence(_ lines: ArraySlice<String>) -> Graph? {
        let participant = #/^(?:participant|actor)\s+([A-Za-z0-9_-]+)(?:\s+as\s+(.+))?$/#
        let message = #/^([A-Za-z0-9_-]+?)\s*(--?>>?)\s*([A-Za-z0-9_-]+)\s*:\s*(.+)$/#
        var graph = Graph()
        for line in lines {
            if let item = line.wholeMatch(of: participant) {
                graph.add(Node(id: String(item.1), label: unquote(item.2 ?? item.1)))
                continue
            }
            guard let item = line.wholeMatch(of: message) else { return nil }
            graph.add(Node(id: String(item.1), label: String(item.1)))
            graph.add(Node(id: String(item.3), label: String(item.3)))
            graph.edges.append(Edge(
                from: String(item.1), to: String(item.3),
                label: String(item.4), dashed: item.2.hasPrefix("--")))
        }
        return graph
    }

    private static func unquote(_ raw: Substring) -> String {
        String(raw).trimmingCharacters(in: CharacterSet(charactersIn: "\""))
    }

    private static func renderGraph(_ graph: Graph, direction: String) -> String? {
        guard !graph.nodes.isEmpty, graph.nodes.count <= 40,
              !graph.edges.contains(where: { $0.from == $0.to }) else { return nil }
        let horizontal = direction == "LR" || direction == "RL"
        let reverse = direction == "RL" || direction == "BT"
        let order = Dictionary(uniqueKeysWithValues: graph.nodes.enumerated().map { ($1.id, $0) })
        var levels: [String: Int] = [:]
        for node in graph.nodes {
            let parents = graph.edges.filter { $0.to == node.id && (order[$0.from] ?? 0) < (order[node.id] ?? 0) }
            levels[node.id] = parents.map { (levels[$0.from] ?? 0) + 1 }.max() ?? 0
        }
        let groups = Dictionary(grouping: graph.nodes, by: { levels[$0.id] ?? 0 })
        let count = (levels.values.max() ?? 0) + 1
        let lanes = groups.values.map(\.count).max() ?? 1
        var positions: [String: CGPoint] = [:]
        for (level, row) in groups {
            let step = CGFloat(reverse ? count - level - 1 : level)
            for (index, node) in row.enumerated() {
                let lane = CGFloat(index) + CGFloat(lanes - row.count) / 2
                positions[node.id] = horizontal
                    ? CGPoint(x: 76 + step * 190, y: 39 + lane * 86)
                    : CGPoint(x: 77 + lane * 160, y: 39 + step * 100)
            }
        }
        let width = horizontal ? 152 + (count - 1) * 190 : 154 + (lanes - 1) * 160
        let height = horizontal ? 78 + (lanes - 1) * 86 : 78 + (count - 1) * 100
        var body = graph.edges.compactMap { edge -> String? in
            guard let first = positions[edge.from], let last = positions[edge.to] else { return nil }
            let delta = CGPoint(x: last.x - first.x, y: last.y - first.y)
            let scale = min(64 / max(1, abs(delta.x)), 20 / max(1, abs(delta.y)))
            let start = CGPoint(x: first.x + delta.x * scale, y: first.y + delta.y * scale)
            let end = CGPoint(x: last.x - delta.x * scale, y: last.y - delta.y * scale)
            return line(start, end, dashed: edge.dashed, arrow: true)
                + text(edge.label, x: (start.x + end.x) / 2, y: (start.y + end.y) / 2 - 6, limit: 25)
        }.joined()
        for node in graph.nodes {
            guard let point = positions[node.id] else { continue }
            body += shape(node.shape, at: point)
            body += text(node.label, x: point.x, y: point.y + 4, limit: 22)
        }
        return drawing(width: width, height: height, body: body)
    }

    private static func renderSequence(_ graph: Graph) -> String? {
        guard !graph.nodes.isEmpty, graph.nodes.count <= 12, !graph.edges.isEmpty,
              !graph.edges.contains(where: { $0.from == $0.to }) else { return nil }
        let height = 72 + graph.edges.count * 39
        var body = ""
        var columns: [String: CGFloat] = [:]
        for (index, node) in graph.nodes.enumerated() {
            let x = CGFloat(78 + 154 * index)
            columns[node.id] = x
            body += line(CGPoint(x: x, y: 52), CGPoint(x: x, y: CGFloat(height - 8)), dashed: true, arrow: false)
            body += shape(.rounded, at: CGPoint(x: x, y: 30))
            body += text(node.label, x: x, y: 34, limit: 22)
        }
        for (index, edge) in graph.edges.enumerated() {
            guard let from = columns[edge.from], let to = columns[edge.to] else { continue }
            let y = CGFloat(78 + index * 39)
            body += line(CGPoint(x: from, y: y), CGPoint(x: to, y: y), dashed: edge.dashed, arrow: true)
            body += text(edge.label, x: (from + to) / 2, y: y - 7, limit: 26)
        }
        return drawing(width: graph.nodes.count * 154, height: height, body: body)
    }

    private static func drawing(width: Int, height: Int, body: String) -> String {
        """
        <svg xmlns="http://www.w3.org/2000/svg" role="img" aria-label="Mermaid diagram"
             width="\(width)" height="\(height)" viewBox="0 0 \(width) \(height)" style="min-width:\(min(width, 360))px">
          \(marker)
          \(body)
        </svg>
        """
    }

    private static func shape(_ shape: Shape, at point: CGPoint) -> String {
        let color = "fill=\"var(--card)\" stroke=\"var(--muted-foreground)\""
        if shape == .diamond {
            return """
                <path d="M \(point.x - 64) \(point.y) l 64 -22 l 64 22 l -64 22 z" \(color)/>
                """
        }
        let radius = shape == .box ? 6 : shape == .rounded ? 12 : 20
        return """
            <rect x="\(point.x - 64)" y="\(point.y - 20)" width="128" height="40" rx="\(radius)" \(color)/>
            """
    }

    private static func line(_ from: CGPoint, _ to: CGPoint, dashed: Bool, arrow: Bool) -> String {
        """
        <line x1="\(from.x)" y1="\(from.y)" x2="\(to.x)" y2="\(to.y)" stroke="var(--muted-foreground)"
              \(dashed ? "stroke-dasharray=\"4 4\"" : "") \(arrow ? "marker-end=\"url(#arrow)\"" : "")/>
        """
    }

    private static func text(_ value: String, x: CGFloat, y: CGFloat, limit: Int) -> String {
        guard !value.isEmpty else { return "" }
        let label = value.count > limit ? String(value.prefix(limit - 1)) + "…" : value
        return """
            <text x="\(x)" y="\(y)" text-anchor="middle" fill="var(--foreground)"
                  font-family="-apple-system, sans-serif" font-size="11"><title>\(WidgetSandbox.escape(value))</title>\(WidgetSandbox.escape(label))</text>
            """
    }
}
