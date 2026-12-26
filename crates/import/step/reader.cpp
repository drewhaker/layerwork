// Layerwork's isolated STEP reader uses Open CASCADE Technology.
// See docs/import.md for OCCT licensing and the binary interface.
#include <BRepCheck_Analyzer.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRep_Tool.hxx>
#include <NCollection_Sequence.hxx>
#include <STEPControl_Reader.hxx>
#include <TCollection_AsciiString.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Face.hxx>

#include <array>
#include <cstdint>
#include <cstdio>
#include <iostream>
#include <vector>

#include "isolation.hxx"

using Triangle = std::array<double, 9>;
constexpr std::size_t max_triangles = 1000000;
constexpr unsigned max_parts = 512;

// The only writes to the binary stream are the header, per-solid counts,
// triangles and end marker. This also bounds output on Windows without rlimits.
static_assert(sizeof(Triangle) == 72);
static_assert(8 + max_parts * 4 + max_triangles * sizeof(Triangle) <= limits::output);

bool mesh_solid(const TopoDS_Shape& solid, std::size_t remaining, std::vector<Triangle>& triangles) {
    if (!BRepCheck_Analyzer(solid).IsValid()) return false;
    BRepMesh_IncrementalMesh mesher(solid, 0.05, false, 0.35, false);
    if (!mesher.IsDone()) return false;

    for (TopExp_Explorer faces(solid, TopAbs_FACE); faces.More(); faces.Next()) {
        const auto& face = TopoDS::Face(faces.Current());
        TopLoc_Location loc;
        const auto mesh = BRep_Tool::Triangulation(face, loc);
        if (mesh.IsNull()) return false;
        const auto& transform = loc.Transformation();
        const bool reverse = (face.Orientation() == TopAbs_REVERSED) != transform.IsNegative();
        for (int index = 1; index <= mesh->NbTriangles(); ++index) {
            if (triangles.size() == remaining) return false;
            int a, b, c;
            mesh->Triangle(index).Get(a, b, c);
            if (reverse) std::swap(b, c);
            const auto p = mesh->Node(a).Transformed(transform);
            const auto q = mesh->Node(b).Transformed(transform);
            const auto r = mesh->Node(c).Transformed(transform);
            // A surface pole can yield duplicate corners in the tessellation.
            if (gp_Vec(p, q).Crossed(gp_Vec(p, r)).SquareMagnitude() < 1e-22) continue;
            triangles.push_back({p.X(), p.Y(), p.Z(), q.X(), q.Y(), q.Z(), r.X(), r.Y(), r.Z()});
        }
    }
    return !triangles.empty();
}

int convert(std::FILE* output) {
    STEPControl_Reader reader;
    if (reader.ReadStream("model.step", std::cin) != IFSelect_RetDone) return 2;
    NCollection_Sequence<TCollection_AsciiString> length, angle, solid_angle;
    reader.FileUnits(length, angle, solid_angle);
    if (length.IsEmpty()) return 3;
    reader.SetSystemLengthUnit(1.0); // output millimeters
    const auto roots = reader.NbRootsForTransfer();
    if (roots == 0 || reader.TransferRoots() != roots) return 4;

    const auto assembly = reader.OneShape();
    unsigned count = 0;
    std::size_t remaining = max_triangles;
    if (std::fwrite("LWS1", 1, 4, output) != 4) return 5;
    // TopExp_Explorer visits each placed instance, even when two components
    // reference the same underlying solid.
    for (TopExp_Explorer solids(assembly, TopAbs_SOLID); solids.More(); solids.Next()) {
        if (++count > max_parts) return 6;
        std::vector<Triangle> triangles;
        if (!mesh_solid(solids.Current(), remaining, triangles)) return 7;
        remaining -= triangles.size();
        const auto n = static_cast<std::uint32_t>(triangles.size());
        if (std::fwrite(&n, sizeof(n), 1, output) != 1 ||
            std::fwrite(triangles.data(), sizeof(Triangle), n, output) != n) return 5;
    }
    if (count == 0) return 4;
    const std::uint32_t end = 0;
    if (std::fwrite(&end, sizeof(end), 1, output) != 1 || std::fflush(output) != 0) return 5;
    return 0;
}

int main() {
    // The reader gets file descriptors for one immutable input and one
    // anonymous output. Keep OCCT's own console diagnostics off the data stream.
    std::FILE* output = geometry_stream();
    if (!output) return 5;
    if (!restrict_converter()) return 8;
    try {
        return convert(output);
    } catch (...) {
        return 9;
    }
}
