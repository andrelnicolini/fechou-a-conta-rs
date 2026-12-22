# Captura e manda cliques/teclas para a janela do app em segundo plano (PostMessage, sem tirar o foco de ninguém).
# Uso: janela.ps1 foto <arquivo> | clique <x> <y> | texto <texto> | tecla <vk> | rolar <x> <y> <passos (+ desce)>
param([string]$acao, [string]$a1, [string]$a2, [string]$a3)
$code = @'
using System; using System.Runtime.InteropServices; using System.Drawing;
public class Jan {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint f);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public struct RECT { public int L, T, R, B; }
  public static void Foto(IntPtr h, string arq) {
    RECT r; GetWindowRect(h, out r);
    var bmp = new Bitmap(r.R - r.L, r.B - r.T);
    using (var g = Graphics.FromImage(bmp)) { var dc = g.GetHdc(); PrintWindow(h, dc, 2); g.ReleaseHdc(dc); }
    bmp.Save(arq);
  }
  public static void Clique(IntPtr h, int x, int y) {
    IntPtr l = (IntPtr)((y << 16) | (x & 0xFFFF));
    PostMessage(h, 0x0200, IntPtr.Zero, l);
    System.Threading.Thread.Sleep(60);
    PostMessage(h, 0x0201, (IntPtr)1, l);
    System.Threading.Thread.Sleep(60);
    PostMessage(h, 0x0202, IntPtr.Zero, l);
  }
  // roda do mouse: o WM_MOUSEWHEEL leva coordenadas de tela; borda da janela = (9, 38) a 125%
  public static void Rolar(IntPtr h, int x, int y, int passos) {
    RECT r; GetWindowRect(h, out r);
    int sx = r.L + x + 9, sy = r.T + y + 38;
    PostMessage(h, 0x0200, IntPtr.Zero, (IntPtr)((y << 16) | (x & 0xFFFF)));
    for (int i = 0; i < Math.Abs(passos); i++) {
      PostMessage(h, 0x020A, (IntPtr)((passos < 0 ? 120 : -120) << 16), (IntPtr)((sy << 16) | (sx & 0xFFFF)));
      System.Threading.Thread.Sleep(40);
    }
  }
  [DllImport("user32.dll")] public static extern short VkKeyScan(char c);
  [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint c, uint t);
  public static void Texto(IntPtr h, string t) {
    foreach (char c in t) { Tecla(h, VkKeyScan(c) & 0xff); System.Threading.Thread.Sleep(20); }
  }
  public static void Tecla(IntPtr h, int vk) {
    int scan = (int)MapVirtualKey((uint)vk, 0) << 16;
    PostMessage(h, 0x0100, (IntPtr)vk, (IntPtr)(1 | scan));
    System.Threading.Thread.Sleep(30);
    PostMessage(h, 0x0101, (IntPtr)vk, (IntPtr)unchecked((int)0xC0000001 | scan));
  }
}
'@
Add-Type -TypeDefinition $code -ReferencedAssemblies System.Drawing
[void][Jan]::SetProcessDPIAware()
$p = Get-Process fechou-a-conta -ErrorAction Stop | Select-Object -First 1
$h = $p.MainWindowHandle
switch ($acao) {
  "foto"   { Start-Sleep -Milliseconds 400; [Jan]::Foto($h, $a1) }
  "clique" { [Jan]::Clique($h, [int]$a1, [int]$a2) }
  "texto"  { [Jan]::Texto($h, $a1) }
  "tecla"  { [Jan]::Tecla($h, [int]$a1) }
  "rolar"  { [Jan]::Rolar($h, [int]$a1, [int]$a2, [int]$a3) }
}
"ok"
