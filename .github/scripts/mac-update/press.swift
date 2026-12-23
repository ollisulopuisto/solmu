// Finds controls of a running program by their accessible name and presses one.
//   press <pid> dump            prints every named element
//   press <pid> press <name>    presses the first element with this name
import ApplicationServices
import Foundation

let arguments = CommandLine.arguments
guard arguments.count >= 3, let pid = Int32(arguments[1]) else { exit(64) }
guard AXIsProcessTrusted() else {
    print("not allowed to read other programs' controls")
    exit(3)
}

func text(_ element: AXUIElement, _ attribute: String) -> String {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success else { return "" }
    return value as? String ?? ""
}

func children(_ element: AXUIElement) -> [AXUIElement] {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, kAXChildrenAttribute as CFString, &value) == .success else { return [] }
    return value as? [AXUIElement] ?? []
}

var seen = 0
func walk(_ element: AXUIElement, _ depth: Int, _ visit: (AXUIElement, String, Int) -> Bool) -> Bool {
    seen += 1
    if depth > 40 || seen > 5000 { return false }
    let names = [kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute].map { text(element, $0) }
    let name = names.first { !$0.isEmpty } ?? ""
    if visit(element, name, depth) { return true }
    return children(element).contains { walk($0, depth + 1, visit) }
}

let program = AXUIElementCreateApplication(pid)
if arguments[2] == "dump" {
    _ = walk(program, 0) { element, name, depth in
        if !name.isEmpty { print(String(repeating: " ", count: depth), text(element, kAXRoleAttribute), name.prefix(120)) }
        return false
    }
    exit(0)
}
guard arguments.count == 4 else { exit(64) }
let pressed = walk(program, 0) { element, name, _ in
    name == arguments[3] && AXUIElementPerformAction(element, kAXPressAction as CFString) == .success
}
exit(pressed ? 0 : 1)
