// The makers of phones people know, and what a phone may call them.

export interface Brand {
  name: string;
  /** The file in `marks/`, where there is one that is free to use. */
  mark?: string;
  /** Other ways a phone writes it. */
  also?: string[];
  /** Whose name it is, where that is another brand here. */
  of?: string;
}

export const BRANDS: Brand[] = [
  { name: "Samsung", mark: "samsung" },
  { name: "Xiaomi", mark: "xiaomi", also: ["mi"] },
  { name: "Redmi", of: "Xiaomi" },
  { name: "POCO", of: "Xiaomi" },
  { name: "Google", mark: "google" },
  { name: "OnePlus", mark: "oneplus" },
  { name: "OPPO", mark: "oppo" },
  { name: "vivo", mark: "vivo" },
  { name: "iQOO", of: "vivo" },
  { name: "realme" },
  { name: "Honor", mark: "honor", also: ["hihonor"] },
  { name: "Huawei", mark: "huawei" },
  { name: "Motorola", mark: "motorola", also: ["moto"] },
  { name: "Nothing" },
  { name: "CMF", of: "Nothing" },
  { name: "Sony", mark: "sony", also: ["sony ericsson", "sony mobile"] },
  { name: "ASUS", mark: "asus", also: ["asustek"] },
  { name: "Fairphone", mark: "fairphone" },
  { name: "Nokia", mark: "nokia" },
  { name: "HMD", also: ["hmd global"] },
  { name: "Lenovo", mark: "lenovo" },
  { name: "TECNO", also: ["tecno mobile"] },
  { name: "Infinix" },
  { name: "itel" },
  { name: "ZTE" },
  { name: "nubia" },
  { name: "TCL" },
  { name: "LG", mark: "lg", also: ["lge", "lg electronics"] },
  { name: "HTC", mark: "htc" },
  { name: "Meizu", mark: "meizu" },
  { name: "Sharp", mark: "sharp" },
  { name: "BlackBerry", mark: "blackberry" },
];

const plain = (name: string) => name.trim().toLowerCase();

export function brandOf(name: string): Brand | undefined {
  const wanted = plain(name);
  return BRANDS.find((brand) => plain(brand.name) === wanted || brand.also?.includes(wanted));
}

/** Whose mark a phone gets: its brand's, or that of the one whose brand it is, where the brand has none. */
export const markFor = ({ brand, maker }: { brand: string; maker: string }): Brand | undefined => {
  const own = brandOf(brand);
  return [own, own?.of && brandOf(own.of), brandOf(maker)].find((found): found is Brand => typeof found === "object" && found.mark !== undefined);
};

/** The brands whose name begins with, or has in it, what was typed: those that begin with it first. */
export function brandsLike(typed: string): Brand[] {
  const wanted = plain(typed);
  if (!wanted) return BRANDS;
  const at = (brand: Brand) => plain(brand.name).indexOf(wanted);
  return BRANDS.filter((brand) => at(brand) >= 0).sort((a, b) => Math.min(at(a), 1) - Math.min(at(b), 1));
}
