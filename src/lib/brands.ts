// Construct once per window. Virtualized rows reuse the same data URLs and
// arbitrary manifest names cannot resolve properties on Object.prototype.
declare const __BRAND_ICONS__: Record<string, string>
export const brandIcons = new Map(Object.entries(__BRAND_ICONS__))
