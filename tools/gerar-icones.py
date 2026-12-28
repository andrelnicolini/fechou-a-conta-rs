"""Gera app/src/icones_dados.rs com os ícones de traço do app antigo (Lucide, licença ISC) e o mapa emoji → ícone.

Lê o <svg id="icones"> e o ICONES de reference/index.html. Cada ícone vira dois textos de caminho SVG: o traço
(tudo) e o fundo (formas fechadas, pintadas a 22% da cor de destaque, como o duotone do antigo).
Rodar de novo quando o original mudar:  python tools/gerar-icones.py
"""
import json
import re
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
html = (RAIZ / "reference/index.html").read_text(encoding="utf-8")
ICONES = json.loads(re.search(r"const ICONES = (\{.*?\});", html).group(1))
svg = re.search(r'<svg id="icones".*?</svg>', html, re.S).group(0)
SIMBOLOS = dict(re.findall(r'<symbol id="i-([a-z0-9-]+)" viewBox="0 0 24 24">(.*?)</symbol>', svg))

# Ícones a mais, desenhados no mesmo estilo (traço 2, 24×24), para emojis frequentes que o antigo deixava como emoji
EXTRAS = {
    "key": '<circle cx="7.5" cy="15.5" r="5.5"/><path d="m21 2-9.6 9.6"/><path d="m15.5 7.5 3 3L22 7l-3-3"/>',
    "star": '<polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/>',
    "image": '<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.09-3.09a2 2 0 0 0-2.82 0L6 21"/>',
    "clock": '<circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/>',
    "circle-help": '<circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/><path d="M12 17h.01"/>',
    "monitor": '<rect x="2" y="3" width="20" height="14" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/>',
    "type": '<polyline points="4 7 4 4 20 4 20 7"/><line x1="9" x2="15" y1="20" y2="20"/><line x1="12" x2="12" y1="4" y2="20"/>',
    "glasses": '<circle cx="6" cy="15" r="4"/><circle cx="18" cy="15" r="4"/><path d="M14 15a2 2 0 0 0-4 0"/><path d="M2.5 13 5 7c.7-1.3 1.4-2 3-2"/><path d="M21.5 13 19 7c-.7-1.3-1.5-2-3-2"/>',
    "calculator": '<rect x="4" y="2" width="16" height="20" rx="2"/><line x1="8" x2="16" y1="6" y2="6"/><path d="M16 14v4"/><path d="M8 10h.01"/><path d="M12 10h.01"/><path d="M16 10h.01"/><path d="M8 14h.01"/><path d="M12 14h.01"/><path d="M8 18h.01"/><path d="M12 18h.01"/>',
    "columns": '<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M12 3v18"/>',
    "award": '<circle cx="12" cy="8" r="6"/><path d="M15.48 12.89 17 22l-5-3-5 3 1.52-9.11"/>',
    "scale": '<path d="m16 16 3-8 3 8c-.87.65-1.92 1-3 1s-2.13-.35-3-1Z"/><path d="m2 16 3-8 3 8c-.87.65-1.92 1-3 1s-2.13-.35-3-1Z"/><path d="M7 21h10"/><path d="M12 3v18"/><path d="M3 7h2c2 0 5-1 7-2 2 1 5 2 7 2h2"/>',
    "info": '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
}
# Para escolher em categorias, fontes, aplicações e na foto do perfil: (emoji, nome, desenho); f="1" pinta o fundo
ESCOLHA = [
    ('☕', 'coffee', '<path f="1" d="M3 8H17V17A4 4 0 0 1 13 21H7A4 4 0 0 1 3 17Z"/><path d="M17 9H18A3.5 3.5 0 0 1 18 16H17"/><path d="M6 2V4M10 2V4M14 2V4"/>'),
    ('🍺', 'beer', '<path f="1" d="M5 8H16V19A2 2 0 0 1 14 21H7A2 2 0 0 1 5 19Z"/><path d="M16 11H17.5A2.5 2.5 0 0 1 17.5 17H16"/><path d="M9 12V17M12 12V17"/><path d="M5 8A3 3 0 0 1 7 3.5A4 4 0 0 1 14 3.5A3 3 0 0 1 16 8"/>'),
    ('🍷', 'wine', '<path d="M8 22H16M12 15V22M7 10H17"/><path f="1" d="M12 15A5 5 0 0 0 17 10C17 8 16.5 6 15.5 2H8.5C7.5 6 7 8 7 10A5 5 0 0 0 12 15Z"/>'),
    ('🍕', 'pizza', '<path f="1" d="M3 6C9 2.5 15 2.5 21 6L12 21.5Z"/><path d="M4.7 9C9.5 6.5 14.5 6.5 19.3 9M10 12H10.01M13.5 11H13.51M12 16H12.01"/>'),
    ('🥖', 'bread', '<path f="1" d="M4 20C1.5 17.5 2 15 5 12L12 5C15 2 17.5 1.5 20 4C22.5 6.5 22 9 19 12L12 19C9 22 6.5 22.5 4 20Z"/><path d="M7 12.5L10 15.5M10.5 9L13.5 12M14 5.5L17 8.5"/>'),
    ('🍎', 'apple', '<path f="1" d="M12 20.9C13.5 20.9 14.8 22 16 22C19 22 22 14 22 9.8A4.9 4.9 0 0 0 17 5C14.8 5 13 6.4 12 7C11 6.4 9.2 5 7 5A4.9 4.9 0 0 0 2 9.8C2 14 5 22 8 22C9.2 22 10.5 20.9 12 20.9Z"/><path d="M10 2C11 2.5 12 4 12 7"/>'),
    ('🥩', 'meat', '<path f="1" d="M12 4C17.5 2 22 5.5 21 11C20 17 14.5 21 9 20.5C4.5 20 1.5 16.5 3.5 12.5C5.2 9 8 9.5 9 7.5C9.7 6 10.3 4.6 12 4Z"/><circle cx="15.5" cy="9" r="2.2"/><path d="M7 15.5C9.5 16.5 13 15.5 15.5 13.5"/>'),
    ('🍰', 'cake', '<path f="1" d="M3 13H21V21H3Z"/><path d="M3 17C5 15.5 7 15.5 9 17C11 18.5 13 18.5 15 17C17 15.5 19 15.5 21 17"/><path d="M12 13V8M7 13V9M17 13V9M12 5V4.5"/>'),
    ('🍦', 'ice-cream', '<path f="1" d="M7 11L12 22L17 11Z"/><path d="M7 11A3 3 0 0 1 6.5 5.5A5.6 5.6 0 0 1 17.5 5.5A3 3 0 0 1 17 11"/>'),
    ('🥕', 'carrot', '<path f="1" d="M2.5 21.5C5 14 7.5 9.5 10 8.5C14 7 17 10 15.5 14C14.5 16.5 10 19 2.5 21.5Z"/><path d="M15 9L21 3M15 9V4.5M15 9H19.5M7 13L9 15M11 15.5L9.5 14"/>'),
    ('🚲', 'bike', '<circle cx="5.5" cy="16.5" r="3.5"/><circle cx="18.5" cy="16.5" r="3.5"/><path d="M5.5 16.5L9 8H15L18.5 16.5M9.8 10L12 16.5L15.5 10M8 6H10M15 8L14.2 5H17"/>'),
    ('🏍', 'motorbike', '<circle cx="5" cy="17" r="3"/><circle cx="19" cy="17" r="3"/><path d="M8 17H13L16.5 11M3 11H8L10 13H15M13 6H15.5L19 14"/>'),
    ('🚚', 'truck', '<rect x="1.5" y="5" width="13" height="12" rx="1.5"/><path f="1" d="M14.5 9H18.5L22 13V17H14.5Z"/><circle cx="6.5" cy="18" r="2"/><circle cx="17.5" cy="18" r="2"/>'),
    ('🚆', 'train', '<rect x="5" y="3" width="14" height="14" rx="3"/><path d="M5 11H19M12 3V11M8.5 14H8.51M15.5 14H15.51M8 17L6 21M16 17L18 21"/>'),
    ('🚢', 'ship', '<path f="1" d="M3 13L12 10L21 13L18.5 19H5.5Z"/><path d="M6.5 12V7H17.5V12M12 10V3M2 21.5C4 20.2 6 20.2 8 21.5C10 22.8 14 22.8 16 21.5C18 20.2 20 20.2 22 21.5"/>'),
    ('🛣', 'road', '<path f="1" d="M8 3H16L21 21H3Z"/><path d="M12 6V8M12 11.5V13.5M12 17V19"/>'),
    ('🧳', 'luggage', '<rect x="5" y="7" width="14" height="13" rx="2"/><path d="M9 7V3H15V7M9.5 11V16M14.5 11V16M8 20V22M16 20V22"/>'),
    ('🗺', 'map', '<path f="1" d="M3 6L9 3L15 6L21 3V18L15 21L9 18L3 21Z"/><path d="M9 3V18M15 6V21"/>'),
    ('⛺', 'tent', '<path f="1" d="M12 4L22 20H2Z"/><path d="M12 11L7.5 20M12 11L16.5 20M12 4L10.5 2M12 4L13.5 2"/>'),
    ('🏔', 'mountain', '<path f="1" d="M8.5 4L14 13L16.5 9.5L22 20H2Z"/><path d="M5.7 10L8 11.5L11.5 9"/>'),
    ('🌳', 'tree', '<path f="1" d="M12 2A5.5 5.5 0 0 0 6.5 7.5A4.5 4.5 0 0 0 7.5 16H16.5A4.5 4.5 0 0 0 17.5 7.5A5.5 5.5 0 0 0 12 2Z"/><path d="M12 10V22M12 14L15 11.5M9 22H15"/>'),
    ('🌸', 'flower', '<circle cx="12" cy="9.5" r="2.2"/><path d="M12 7.3A2.7 2.7 0 1 1 14.2 9A2.7 2.7 0 1 1 13.3 11.3A2.7 2.7 0 1 1 10.7 11.3A2.7 2.7 0 1 1 9.8 9A2.7 2.7 0 1 1 12 7.3M12 14V22M12 20C9.5 20 8 18.5 8 16.5M12 20C14.5 20 16 18.5 16 16.5"/>'),
    ('🪴', 'plant', '<path f="1" d="M6.5 15H17.5L16 22H8Z"/><path d="M12 15V8M12 10C8 10 6 8 6 4C10 4 12 6 12 10M12 8C12 5 14 3 18 3C18 7 16 9 12 9"/>'),
    ('🐱', 'cat', '<path f="1" d="M4 4L8 7C10.5 6.2 13.5 6.2 16 7L20 4V13A8 8 0 0 1 4 13Z"/><path d="M9 12V12.5M15 12V12.5M11 15.5H13L12 16.5Z"/>'),
    ('🐾', 'paw', '<path f="1" d="M12 12C9 12 6 15.5 6 18C6 20 7.5 21 9.3 20.5C11 20 13 20 14.7 20.5C16.5 21 18 20 18 18C18 15.5 15 12 12 12Z"/><circle cx="5" cy="11" r="1.8"/><circle cx="9.3" cy="6" r="1.9"/><circle cx="14.7" cy="6" r="1.9"/><circle cx="19" cy="11" r="1.8"/>'),
    ('🐟', 'fish', '<path f="1" d="M2 12C5 7 9.5 5.5 13 6.5C15 7.1 16.7 9 18 12C16.7 15 15 16.9 13 17.5C9.5 18.5 5 17 2 12Z"/><path d="M18 12L22 7.5V16.5ZM7 11V11.01M11.5 9C12.7 11 12.7 13 11.5 15"/>'),
    ('❤', 'heart', '<path f="1" d="M12 21L5 14C3.5 12.5 2 10.8 2 8.5A5.5 5.5 0 0 1 7.5 3C9.3 3 10.5 3.5 12 5C13.5 3.5 14.7 3 16.5 3A5.5 5.5 0 0 1 22 8.5C22 10.8 20.5 12.5 19 14Z"/>'),
    ('💎', 'gem', '<path f="1" d="M6 3H18L22 9L12 21.5L2 9Z"/><path d="M2 9H22M12 21.5L8 9L11 3M12 21.5L16 9L13 3"/>'),
    ('👑', 'crown', '<path f="1" d="M2.5 6L7 11L12 4L17 11L21.5 6L19.5 18H4.5Z"/><path d="M5 21.5H19"/>'),
    ('🎵', 'music', '<circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/><path d="M9 18V5L21 3V16M9 9L21 7"/>'),
    ('🎧', 'headphones', '<path d="M3 15V12A9 9 0 0 1 21 12V15"/><rect x="2.5" y="14" width="5" height="7" rx="2"/><rect x="16.5" y="14" width="5" height="7" rx="2"/>'),
    ('🎤', 'mic', '<rect x="9" y="2" width="6" height="12" rx="3"/><path d="M5 11A7 7 0 0 0 19 11M12 18V22M8.5 22H15.5"/>'),
    ('🎸', 'guitar', '<path f="1" d="M12.5 11.5C11 10 8.5 10.3 7.8 12.2C7.3 13.5 6.5 13.7 5.2 14C2.5 14.7 1.8 17.5 4 19.8C6.3 22.2 9.3 21.5 10 18.8C10.3 17.5 10.5 16.7 11.8 16.2C13.7 15.5 14 13 12.5 11.5Z"/><path d="M12 12L19.5 4.5M18 3L21 6M8 16H8.01"/>'),
    ('📖', 'book', '<path f="1" d="M12 6C9.5 4 6 3.5 2 4V19C6 18.5 9.5 19 12 21C14.5 19 18 18.5 22 19V4C18 3.5 14.5 4 12 6Z"/><path d="M12 6V21"/>'),
    ('📰', 'newspaper', '<path f="1" d="M6 3H21V19A2 2 0 0 1 19 21H5A2 2 0 0 0 7 19V4Z"/><path d="M5 21A2 2 0 0 1 3 19V9H6M10 7H17V11H10ZM10 14.5H17M10 17.5H14"/>'),
    ('✂', 'scissors', '<circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M8.5 7.7L20 17M8.5 16.3L20 7"/>'),
    ('💄', 'lipstick', '<rect x="7" y="12" width="10" height="10" rx="1.5"/><path d="M9 12V8.5H15V12"/><path f="1" d="M9.5 8.5V5L14.5 2V8.5Z"/>'),
    ('🦷', 'tooth', '<path f="1" d="M12 5C10 3.5 7.5 2.5 5.5 4C3.3 5.7 3.7 9 5 12C6 14.5 6 21 8 21C10 21 9.5 15 12 15C14.5 15 14 21 16 21C18 21 18 14.5 19 12C20.3 9 20.7 5.7 18.5 4C16.5 2.5 14 3.5 12 5Z"/>'),
    ('💉', 'syringe', '<path d="M17 3L21 7M19 5L16 8M3 21L7.5 16.5M10 10L12 12M13 7L15 9"/><path f="1" d="M14 5L19 10L11 18H6V13Z"/>'),
    ('🚿', 'shower', '<path f="1" d="M4 12A8 8 0 0 1 20 12Z"/><path d="M12 4V2M8 15.5V16.5M12 15.5V16.5M16 15.5V16.5M8 20V21M12 20V21M16 20V21"/>'),
    ('🛁', 'bath', '<path f="1" d="M2 12H22V14A5 5 0 0 1 17 19H7A5 5 0 0 1 2 14Z"/><path d="M5 12V5.5A2.5 2.5 0 0 1 9.7 4.5M8 7L11.5 4M7 19L6 21.5M17 19L18 21.5"/>'),
    ('🛏', 'bed', '<path f="1" d="M2 13H22V18H2Z"/><path d="M2 21V5M22 21V13A3 3 0 0 0 19 10H11V13M6.5 10.5V10.51"/>'),
    ('🛋', 'sofa', '<path f="1" d="M2 11A2 2 0 0 1 6 11V14H18V11A2 2 0 0 1 22 11V18H2Z"/><path d="M4 9V7A2 2 0 0 1 6 5H18A2 2 0 0 1 20 7V9M12 5V14M5 18V20M19 18V20"/>'),
    ('🔥', 'flame', '<path f="1" d="M12 2C13 6 18 8.5 18 14.5A6 6 0 0 1 6 14.5C6 12 7 10.5 8.5 9.5C8.7 11 9.3 12 10.5 12.5C12 10 10.5 6 12 2Z"/>'),
    ('❄', 'snowflake', '<path d="M12 2V22M3.3 7L20.7 17M20.7 7L3.3 17M9.5 3.5L12 6L14.5 3.5M9.5 20.5L12 18L14.5 20.5M3 10.5L6.5 9.5L5.5 6M21 13.5L17.5 14.5L18.5 18M21 10.5L17.5 9.5L18.5 6M3 13.5L6.5 14.5L5.5 18"/>'),
    ('💨', 'wind', '<path d="M2 8H11A3 3 0 1 0 8.5 3.5M2 12H18A3.5 3.5 0 1 1 15 17M2 16H9A2.8 2.8 0 1 1 6.5 20"/>'),
    ('🔨', 'hammer', '<path d="M13 11L4.5 19.5A1.5 1.5 0 0 1 2.5 17.5L11 9"/><path f="1" d="M9 6L13 2C16 2 18 3 20 5L18.5 6.5L22 10L18.5 13.5L15 10L13 11L9 7Z"/>'),
    ('🏭', 'factory', '<path f="1" d="M2 21V9L8 13V9L14 13V3H20V21Z"/><path d="M6.5 17H6.51M11 17H11.01M15.5 17H15.51"/>'),
    ('⌚', 'watch', '<circle cx="12" cy="12" r="6"/><path d="M12 9V12L14 13.5M8.5 7L9.3 2H14.7L15.5 7M8.5 17L9.3 22H14.7L15.5 17"/>'),
    ('🎫', 'ticket', '<path f="1" d="M2 6H22V10A2 2 0 0 0 22 14V18H2V14A2 2 0 0 0 2 10Z"/><path d="M14 6V8M14 11V13M14 16V18"/>'),
    ('🛡', 'shield', '<path f="1" d="M12 2.5L20 5.5V12C20 17 16.5 20 12 21.5C7.5 20 4 17 4 12V5.5Z"/><path d="M8.5 12L11 14.5L15.5 9.5"/>'),
    ('⛪', 'church', '<path f="1" d="M5 21V12L12 7L19 12V21Z"/><path d="M12 7V2M10 4H14M10 21V17A2 2 0 0 1 14 17V21M2 21H22"/>'),
    ('🙏', 'hands', '<path f="1" d="M12 4V20H7L4 16C4 13 6 11 8 10L10.5 4.5C10.8 3.7 12 3.5 12 4.5Z"/><path f="1" d="M12 4V20H17L20 16C20 13 18 11 16 10L13.5 4.5C13.2 3.7 12 3.5 12 4.5Z"/>'),
    ('📣', 'megaphone', '<path f="1" d="M3 10L18 4V18L3 14Z"/><path d="M7 15V18.5A2.5 2.5 0 0 0 12 18.5V16.5M21 9V13"/>'),
    ('🧸', 'bear', '<circle cx="6.5" cy="6" r="2.8"/><circle cx="17.5" cy="6" r="2.8"/><circle cx="12" cy="13" r="8"/><path d="M9 11V11.01M15 11V11.01M10 16C11 17 13 17 14 16M12 14V14.01"/>'),
    ('🧺', 'basket', '<path f="1" d="M3 10H21L19 20H5Z"/><path d="M7 10L10 3M17 10L14 3M9 13.5V16.5M12 13.5V16.5M15 13.5V16.5"/>'),
    ('🌧', 'rain', '<path f="1" d="M6.5 15A4.5 4.5 0 0 1 6.5 6A6 6 0 0 1 17.5 7A4 4 0 0 1 17.5 15Z"/><path d="M8 18L7 21M12 18L11 21M16 18L15 21"/>'),
    ('🔋', 'battery', '<rect x="2" y="7" width="17" height="10" rx="2"/><path d="M22 11V13M6 10.5V13.5M10 10.5V13.5"/>'),
    ('🎲', 'dice', '<rect x="3" y="3" width="18" height="18" rx="3"/><path d="M8 8H8.01M16 8H16.01M12 12H12.01M8 16H8.01M16 16H16.01"/>'),
    ('⚽', 'ball', '<circle cx="12" cy="12" r="10"/><path d="M12 7.5L16.3 10.6L14.7 15.6H9.3L7.7 10.6ZM12 7.5V2.5M16.3 10.6L21.2 9M14.7 15.6L17.8 19.8M9.3 15.6L6.2 19.8M7.7 10.6L2.8 9"/>'),
    ('🏊', 'swim', '<circle cx="17" cy="7" r="2.2"/><path d="M4 13L9 7.5L15 13M9 7.5L12.5 5M2 17C4 15.5 6 15.5 8 17C10 18.5 14 18.5 16 17C18 15.5 20 15.5 22 17M2 21C4 19.5 6 19.5 8 21C10 22.5 14 22.5 16 21C18 19.5 20 19.5 22 21"/>'),
    ('🚕', 'taxi', '<path f="1" d="M3 12L5.5 7H18.5L21 12V18H3Z"/><path d="M9 7V4H15V7M3 12H21M6.5 15H6.51M17.5 15H17.51M5 18V20M19 18V20"/>'),
    ('🪑', 'chair', '<path f="1" d="M6 12H18V15H6Z"/><path d="M7 12V3H17V12M7 15V21M17 15V21M7 7H17"/>'),
    ('🧊', 'fridge', '<rect x="5" y="2" width="14" height="19" rx="2"/><path d="M5 9H19M8.5 5V6.5M8.5 12V15M7.5 21V22M16.5 21V22"/>'),
    ('🥪', 'snack', '<path f="1" d="M3 11A9 7 0 0 1 21 11Z"/><path f="1" d="M3 17H21A3.5 3.5 0 0 1 17.5 20.5H6.5A3.5 3.5 0 0 1 3 17Z"/><path d="M3 14C5 12.5 6.5 15.5 9 14C11 12.7 13 15.5 15 14C17 12.7 19 15.3 21 14"/>'),
    ('🙂', 'smile', '<circle cx="12" cy="12" r="10"/><path d="M8 14C9.5 17 14.5 17 16 14M9 9V9.01M15 9V9.01"/>'),
    ('😎', 'cool', '<circle cx="12" cy="12" r="10"/><path d="M8.5 16C10 17.3 14 17.3 15.5 16M2.5 9H21.5"/><path f="1" d="M5.5 9H11V10.5A2.7 2.7 0 0 1 5.5 10.5Z"/><path f="1" d="M13 9H18.5V10.5A2.7 2.7 0 0 1 13 10.5Z"/>'),
    ('👩', 'woman', '<path f="1" d="M5.5 14V8.5A6.5 6.5 0 0 1 18.5 8.5V14Z"/><path d="M8.5 9C11 9 13 8 14 6C14.5 7.5 15 8.5 15.5 9M4 22A8 5 0 0 1 20 22"/>'),
    ('👨', 'man', '<circle cx="12" cy="8.5" r="5.5"/><path d="M6.7 7.5C9.5 8.5 13.5 7.5 15 4.5M17.2 7.5C16 7 15.2 6 15 4.5"/><path f="1" d="M4 22A8 5.5 0 0 1 20 22Z"/>'),
    ('👵', 'elder-woman', '<circle cx="12" cy="3.3" r="1.8"/><circle cx="12" cy="10.5" r="5.3"/><path d="M8.3 10H10.7M13.3 10H15.7M10.3 13C11.3 13.7 12.7 13.7 13.7 13"/><path f="1" d="M4 22A8 4.5 0 0 1 20 22Z"/>'),
    ('👴', 'elder-man', '<circle cx="12" cy="8" r="5.5"/><path f="1" d="M6.7 9.5C7 16.5 17 16.5 17.3 9.5C15 11.3 13.5 11.3 12 10.5C10.5 11.3 9 11.3 6.7 9.5Z"/><path d="M10 6.5V6.51M14 6.5V6.51M4 22C4.5 19.5 6 18 8 17.2M20 22C19.5 19.5 18 18 16 17.2"/>'),
    ('🧑\u200d💼', 'worker', '<circle cx="12" cy="6.5" r="4.5"/><path f="1" d="M4 22V20A6 6 0 0 1 10 14H14A6 6 0 0 1 20 20V22Z"/><path d="M12 14L10.8 18.5L12 21L13.2 18.5Z"/>'),
]
SIMBOLOS.update(EXTRAS)
SIMBOLOS.update({n: d for _, n, d in ESCOLHA})
# Símbolos dos bancos: desenhos próprios, de uma cor só, que lembram cada banco sem copiar o logotipo. A chave é o nome.
BANCOS = {
    "b-arco": '<path d="M6 20V5M6 11A6 6 0 0 1 18 11V20"/>',
    "b-pedras": '<ellipse cx="12" cy="18" rx="8.5" ry="3.4"/><ellipse cx="12" cy="11.3" rx="6" ry="2.9"/><ellipse cx="12" cy="5.4" rx="3.6" ry="2.4"/>',
    "b-losango": '<polygon points="12 2 22 12 12 22 2 12"/><circle cx="12" cy="12" r="3.4"/>',
    "b-infinito": '<path d="M12 12C10 9.3 8 8 6 8A4 4 0 1 0 6 16C8 16 10 14.7 12 12ZM12 12C14 14.7 16 16 18 16A4 4 0 0 0 18 8C16 8 14 9.3 12 12Z"/>',
    "b-broto": '<path d="M6 21H18M12 21V11"/><path f="1" d="M12 13C12 8.5 9 6 3.5 6C3.5 10.5 6.5 13 12 13Z"/><path f="1" d="M12 10C12 5.5 15 3 20.5 3C20.5 7.5 17.5 10 12 10Z"/>',
    "b-trevo": '<circle cx="12" cy="6.5" r="4"/><circle cx="7" cy="13" r="4"/><circle cx="17" cy="13" r="4"/><path d="M12 12V22"/>',
    "b-hexagono": '<polygon points="12 2 20.5 7 20.5 17 12 22 3.5 17 3.5 7"/><polygon points="12 8 15.5 10 15.5 14 12 16 8.5 14 8.5 10"/>',
    "b-cuia": '<path f="1" d="M6.5 9.5H16.5C18.5 13 18.5 21 11.5 21C4.5 21 4.5 13 6.5 9.5Z"/><path d="M11.5 9.5L16 2.5H19.5"/>',
    "b-avanco": '<path d="M5 5L12 12L5 19M12.5 5L19.5 12L12.5 19"/>',
    "b-trigo": '<path d="M12 22V9"/><path f="1" d="M12 9C9.5 7 9.5 4.5 12 2C14.5 4.5 14.5 7 12 9Z"/><path f="1" d="M12 14C8.5 14 6.5 12 6.5 9C10 9 12 11 12 14Z"/><path f="1" d="M12 14C15.5 14 17.5 12 17.5 9C14 9 12 11 12 14Z"/><path f="1" d="M12 19.5C8.5 19.5 6.5 17.5 6.5 14.5C10 14.5 12 16.5 12 19.5Z"/><path f="1" d="M12 19.5C15.5 19.5 17.5 17.5 17.5 14.5C14 14.5 12 16.5 12 19.5Z"/>',
}
SIMBOLOS.update(BANCOS)
MAPA_BANCOS = {k: k for k in BANCOS}
# setas finas, nuvem e os que se confundiam
MAIS = [
    ("◀", "chevron-left", '<path d="m15 18-6-6 6-6"/>'),
    ("▶", "chevron-right", '<path d="m9 18 6-6-6-6"/>'),
    ("▲", "chevron-up", '<path d="m18 15-6-6-6 6"/>'),
    ("▼", "chevron-down", '<path d="m6 9 6 6 6-6"/>'),
    ("☁", "cloud", '<path f="1" d="M17.5 19H9A7 7 0 1 1 15.71 10H17.5A4.5 4.5 0 1 1 17.5 19Z"/>'),
    ("🗓", "calendar-check", '<path d="M8 2v4M16 2v4M3 10h18"/><rect x="3" y="4" width="18" height="18" rx="2"/><path d="m9 16 2 2 4-4"/>'),
    ("🕰", "history", '<path d="M3 12A9 9 0 1 0 12 3A9.75 9.75 0 0 0 5.26 5.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/>'),
    ("🎄", "tree-pine", '<path f="1" d="M12 2L17 8.5H15L19 13.5H16.5L21 19H3L7.5 13.5H5L9 8.5H7Z"/><path d="M12 19V22"/>'),
]
SIMBOLOS.update({n: d for _, n, d in MAIS})
MAPA = dict(ICONES)
MAPA.update({"🔑": "key", "⭐": "star", "🖼": "image", "🕘": "clock", "❓": "circle-help", "💻": "monitor",
             "ℹ": "info", "📒": "notebook-pen", "🗂": "folder", "♻": "refresh-cw", "⬆": "upload", "👀": "eye",
             "🔤": "type", "👓": "glasses", "🕶": "glasses", "♿": "glasses", "🧮": "calculator", "✍": "pencil",
             "👤": "user", "🧱": "columns", "🏆": "award", "⚖": "scale", "🧠": "lightbulb", "✨": "star"})
MAPA.update({e: n for e, n, _ in ESCOLHA + MAIS})
MAPA.update({"🖥": "monitor"})
MAPA.update(MAPA_BANCOS)
# bolinhas coloridas (PONTOS do antigo)
PONTOS = {"🔴": "#dc2626", "🟠": "#d97706", "🟡": "#eab308", "🟢": "#16a34a"}


def n(x):
    return f"{float(x):g}"


def caminho(tag, a):
    """(d, fechado) de um elemento SVG."""
    g = lambda k, p=0: float(a.get(k, p))
    if tag == "path":
        if a.get("f"):
            return a["d"], True
        # juntando vários caminhos num só, o "m" do começo deixaria de ser a partir do 0,0: vira "M" (e os pares
        # seguintes, que com "m" eram linhas relativas, ganham o "l")
        m = re.match(r"m\s*(-?[\d.]+)[\s,]*(-?(?:\d+\.?\d*|\.\d+))\s*(.*)$", a["d"], re.S)
        if not m:
            return a["d"], False
        x, y, resto = m.groups()
        return f"M{x} {y}" + ("l" if re.match(r"[-\d.]", resto) else "") + resto, False
    if tag == "line":
        return f"M{n(g('x1'))} {n(g('y1'))}L{n(g('x2'))} {n(g('y2'))}", False
    if tag in ("polyline", "polygon"):
        p = a["points"].split()
        pares = [f"{p[i]} {p[i + 1]}" for i in range(0, len(p) - 1, 2)] if "," not in a["points"] else [q.replace(",", " ") for q in p]
        d = "M" + "L".join(pares)
        return (d + "Z", True) if tag == "polygon" else (d, False)
    if tag in ("circle", "ellipse"):
        cx, cy = g("cx"), g("cy")
        rx = g("r") if tag == "circle" else g("rx")
        ry = g("r") if tag == "circle" else g("ry")
        return (f"M{n(cx - rx)} {n(cy)}A{n(rx)} {n(ry)} 0 1 0 {n(cx + rx)} {n(cy)}"
                f"A{n(rx)} {n(ry)} 0 1 0 {n(cx - rx)} {n(cy)}Z"), a.get("fill") != "currentColor"
    if tag == "rect":
        x, y, w, h = g("x"), g("y"), g("width"), g("height")
        rx = g("rx", a.get("ry", 0))
        ry = g("ry", rx)
        if rx == 0:
            return f"M{n(x)} {n(y)}h{n(w)}v{n(h)}h{n(-w)}Z", True
        return (f"M{n(x + rx)} {n(y)}H{n(x + w - rx)}A{n(rx)} {n(ry)} 0 0 1 {n(x + w)} {n(y + ry)}V{n(y + h - ry)}"
                f"A{n(rx)} {n(ry)} 0 0 1 {n(x + w - rx)} {n(y + h)}H{n(x + rx)}A{n(rx)} {n(ry)} 0 0 1 {n(x)} {n(y + h - ry)}"
                f"V{n(y + ry)}A{n(rx)} {n(ry)} 0 0 1 {n(x + rx)} {n(y)}Z"), True
    raise ValueError(tag)


def icone(corpo):
    traco, fundo = [], []
    for tag, attrs in re.findall(r"<([a-z]+)\s([^>]*?)/?>", corpo):
        a = dict(re.findall(r'([a-z0-9-]+)="([^"]*)"', attrs))
        d, fechado = caminho(tag, a)
        traco.append(d)
        if fechado:
            fundo.append(d)
    return " ".join(traco), " ".join(fundo)


usados = sorted(set(MAPA.values()))
dados = {k: icone(SIMBOLOS[k]) for k in usados}

rs = ["//! GERADO por tools/gerar-icones.py — não editar à mão.",
      "//! Ícones de traço do app antigo (Lucide, licença ISC: <https://lucide.dev/license>): emoji → ícone, e o",
      "//! caminho SVG (24×24) do traço e do fundo (formas fechadas) de cada ícone. A lógica fica em `src/icones.rs`.",
      "",
      "/// (emoji sem U+FE0F, nome do ícone)",
      "pub const MAPA: &[(&str, &str)] = &["]
rs += [f'    ("{e}", "{k}"),' for e, k in sorted(MAPA.items())]
rs += ["];", "", "/// (emoji, cor da bolinha)", "pub const PONTOS: &[(&str, &str)] = &["]
rs += [f'    ("{e}", "{c}"),' for e, c in PONTOS.items()]
rs += ["];", "", "/// (nome, traço, fundo)", "pub const CAMINHOS: &[(&str, &str, &str)] = &["]
rs += [f'    ("{k}", "{t}", "{f}"),' for k, (t, f) in dados.items()]
rs += ["];", ""]
(RAIZ / "app/src/icones_dados.rs").write_text("\n".join(rs), encoding="utf-8", newline="\n")
print(len(MAPA), "emojis,", len(dados), "ícones")
