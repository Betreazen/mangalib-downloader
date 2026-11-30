// Единственное место, где зовётся convertFileSrc (спека § 6.3). Только
// `paths.map((p) => fileSrc(p))`: голый `map(convertFileSrc)` подставляет
// индекс в параметр protocol и ломает URL (грабли v2). data:-адреса фейка
// проходят как есть.
import { convertFileSrc } from "@tauri-apps/api/core";

export const fileSrc = (p: string) => (p.startsWith("data:") ? p : convertFileSrc(p));
