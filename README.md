# PC Transfer

Ek PC se doosre PC me files aur folders bhejne ka chhota sa tool, Rust me likha hua.
Ye **LAN (Ethernet) cable, Wi-Fi ya mobile hotspot** pe chalta hai. Internet ki zaroorat nahi hai.

## USB A-to-A cable se transfer kyon nahi ho raha?

Normal **USB A-to-A cable ke andar sirf taar hote hain, koi chip nahi hoti.**

- Dono PC ke USB-A port **"host"** hote hain. Host sirf "device" (pendrive, mouse, phone) se baat kar sakta hai.
  Do host aapas me baat nahi kar sakte, isliye Windows ko kuch dikhega hi nahi.
- Ulta, dono PC ke 5V power aapas me jud jaate hain. Isse **USB port ya motherboard kharab ho sakta hai.**
  **Is cable ko do PC ke beech mat lagao.** (Ye cable kuch khaas kaamon ke liye hoti hai, jaise kuch hard-disk enclosures ya service tools.)

Koi bhi software is cable ko kaam nahi karwa sakta, kyonki problem hardware me hai.

### Kya kaam karega

| Tareeka | Kya chahiye | Speed |
|---|---|---|
| **LAN cable (best)** | Ek normal Ethernet cable (₹100-200). Dono PC ke LAN port me lagao. | ~100 MB/s (Gigabit) |
| **Wi-Fi / hotspot** | Dono PC same Wi-Fi pe, ya ek PC/phone ka hotspot | 5-40 MB/s |
| USB data-link cable | "USB 3.0 Data Transfer / Bridge cable" (PL27A1 chip wali). Ye beech me ek chhota box hota hai. Iske saath apna software aata hai. | ~50-200 MB/s |

Ye software pehle do tareekon ke liye hai.

## Kaise use karein

### 1. Program download karo
GitHub repo me **Actions → build** me jao, latest run kholo, aur `pc-transfer-windows` download karo.
Usme `pc-transfer.exe` milega. **Dono PC** pe copy karo. Install nahi karna padta.

Ya khud build karo:
```bash
cargo build --release
```

### 2. Connect karo
- **LAN cable:** dono PC ke Ethernet port me cable lagao. 20-30 second ruko.
  Windows khud se dono ko `169.254.x.x` IP de deta hai. Kuch set karne ki zaroorat nahi.
  (Aaj kal ke sab LAN ports me normal cable chal jaati hai, "crossover" cable nahi chahiye.)
- **Wi-Fi:** dono PC same Wi-Fi ya hotspot se jodo.

### 3. Receiver PC (jisme files aani hain)
`pc-transfer.exe` pe double-click karo, **1 (Receive)** chuno.
Windows Firewall poochhe to **"Allow access"** dabao (Private aur Public dono tick karo).
Screen pe is PC ke IP addresses dikhenge.

Files `Downloads\PC-Transfer` folder me aayengi.

### 4. Sender PC (jisse files bhejni hain)
`pc-transfer.exe` pe double-click karo, **2 (Send)** chuno.
Files/folders ko window me **drag & drop** karo (har ek ke baad Enter), phir khaali Enter.
IP poochhe to bas Enter dabao: program receiver ko khud dhoondh lega.

**Shortcut:** files/folders ko seedha `pc-transfer.exe` ke icon pe drag karke chhod do. Bhejna shuru ho jayega.

### Command line
```bash
pc-transfer receive
```
```bash
pc-transfer receive --dir D:\Backup
```
```bash
pc-transfer send "C:\Users\Me\Pictures" movie.mp4
```
```bash
pc-transfer send --to 169.254.12.34 movie.mp4
```

## Problem aaye to

- **"koi receiver nahi mila"**: receiver PC pe screen pe dikh raha IP dekho aur sender pe woh IP daalo.
  Firewall me "Allow" kiya hai, ye check karo.
- **LAN cable lagane ke baad bhi connect nahi hota**: Windows me network ko *Private* set karo
  (Settings → Network → Ethernet → Private). Ya kuch der ke liye firewall band karke try karo.
- Ek baar me ek se zyada files/folders bhej sakte ho. Agar receiver pe same naam ki file pehle se hai
  to nayi file `naam (1).ext` ban jayegi. Kuch overwrite nahi hota.

## Kaise kaam karta hai (technical)

- TCP port **47800** pe data jaata hai, UDP port **47801** pe receiver ko broadcast se dhoondha jaata hai.
- Har file pehle `.part` naam se likhi jaati hai, poori aane ke baad asli naam milta hai.
  Isliye adhoori file kabhi asli naam se nahi bachti.
- Aakhir me receiver total bytes confirm karta hai.
- Network se aaye path check hote hain (`..`, drive letter, absolute path reject), taaki koi file
  receive folder ke bahar na likhi ja sake.
- Data encrypted **nahi** hai. Ye apne ghar/office ke trusted network ya direct cable ke liye hai.
  Receiver sirf tab chalao jab transfer karna ho.
