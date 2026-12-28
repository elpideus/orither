// The addresses. The words are in `i18n/`, one file for each language.

export const REPO = "https://github.com/elpideus/orither";
const latest = `${REPO}/releases/latest/download`;

export const downloads = [
  { id: "windows", label: "Windows", href: `${latest}/Orither-Setup-x64.exe` },
  { id: "appimage", label: "Linux", href: `${latest}/Orither-x86_64.AppImage` },
  { id: "deb", label: "Debian, Ubuntu", href: `${latest}/orither_amd64.deb` },
  { id: "rpm", label: "Fedora, openSUSE", href: `${latest}/orither.x86_64.rpm` },
] as const;
