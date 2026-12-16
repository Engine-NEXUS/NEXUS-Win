/**
 * The Circuit Lab window (plan 241, phase C0): an empty shell. The 3D board viewer arrives in C1 and loads only
 * when this window is open, so nothing here may import Three.js yet. Placement and size belong to Rust
 * (`panel_layout`, twice the response sidebar); Escape and Shift+Left/Right are handled by `UnifiedSidebar`.
 */
export function CircuitLabApp() {
  return (
    <div className="circuit-lab" data-testid="circuit-lab">
      <div className="sidebar-drag-strip" data-tauri-drag-region />
      <div className="circuit-lab-empty">
        <h2 className="circuit-lab-title">Circuit Lab</h2>
        <p className="circuit-lab-hint">The 3D workbench is coming. Press Escape to close.</p>
      </div>
    </div>
  );
}
