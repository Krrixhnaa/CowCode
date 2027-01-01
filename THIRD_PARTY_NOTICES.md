# Third-Party Notices

CowCode includes open-source font assets and a self-contained portable C/C++ toolchain:

## Fonts (`assets/fonts/`)
1. **`JetBrains Mono NL`** (`assets/fonts/JetBrainsMonoNL-Regular.ttf`)
   - Source: https://github.com/JetBrains/JetBrainsMono
   - License: SIL Open Font License 1.1 (OFL-1.1)
   - Copyright 2020 The JetBrains Mono Project Authors

2. **`Inter`** (`assets/fonts/Inter-Regular.ttf`)
   - Source: https://github.com/rsms/inter
   - License: SIL Open Font License 1.1 (OFL-1.1)
   - Copyright (c) 2016 The Inter Project Authors

3. **`@vscode/codicons`** (`assets/fonts/codicon.ttf`)
   - Source: https://github.com/microsoft/vscode-codicons
   - License: Creative Commons Attribution 4.0 International (CC-BY-4.0) / MIT
   - Copyright (c) Microsoft Corporation

4. **`seti-ui`** (`assets/fonts/seti.ttf`)
   - Source: https://github.com/jesseweed/seti-ui
   - License: MIT
   - Copyright (c) 2014 Jesse Weed

## Bundled C/C++ Compiler Toolchain (`toolchain/`)
CowCode includes a portable C/C++ compiler distribution derived from the WinLibs MinGW-w64 UCRT x86_64 GCC 16.2.0 build (`BrechtSanders.WinLibs.POSIX.UCRT`):
- GCC (`gcc`, `g++`, `cc1`, `cc1plus`, `libstdc++`, `libgcc`): GNU General Public License v3 with GCC Runtime Library Exception
- GNU Binutils (`as`, `ld`, `ar`, `ranlib`, `strip`): GNU General Public License v3
- MinGW-w64 CRT & Win32 API Headers (`x86_64-w64-mingw32`): Zope Public License / MIT / Public Domain
- `winpthreads`: MIT / BSD-style license
