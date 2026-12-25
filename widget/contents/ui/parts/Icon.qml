import QtQuick
import QtQuick.Shapes
import "."

// A line drawing, given as the path of an SVG.
Item {
    id: icon
    property string path
    property real box: 22
    property real stroke: 1.8
    property color color: Style.soft
    property color fill: "transparent"
    implicitWidth: box
    implicitHeight: box
    // Drawn into a picture first, because the drawing itself ignores the edges of a list that scrolls.
    layer.enabled: true
    layer.smooth: true
    Shape {
        width: icon.box
        height: icon.box
        scale: Math.min(icon.width, icon.height) / icon.box
        transformOrigin: Item.TopLeft
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeColor: icon.color
            strokeWidth: icon.stroke
            fillColor: icon.fill
            capStyle: ShapePath.RoundCap
            joinStyle: ShapePath.RoundJoin
            PathSvg { path: icon.path }
        }
    }
}
