#include "desenho_simples.h"

#include <windows.h>
#include <dxgi.h>

#include <cstring>

namespace {

constexpr wchar_t kEscolha[] = L"RAPINA_DESENHO";
constexpr wchar_t kAtivo[] = L"RAPINA_DESENHO_SIMPLES";

using LoadLibraryWFn = HMODULE(WINAPI*)(LPCWSTR);
using LoadLibraryExWFn = HMODULE(WINAPI*)(LPCWSTR, HANDLE, DWORD);

LoadLibraryWFn g_load_library_w = nullptr;
LoadLibraryExWFn g_load_library_ex_w = nullptr;

bool EhDirect3D11(LPCWSTR nome) {
  if (!nome) return false;
  LPCWSTR base = nome;
  for (LPCWSTR p = nome; *p; ++p) {
    if (*p == L'\\' || *p == L'/') base = p + 1;
  }
  return ::lstrcmpiW(base, L"d3d11.dll") == 0;
}

HMODULE WINAPI SemDirect3D11W(LPCWSTR nome) {
  if (EhDirect3D11(nome)) {
    ::SetLastError(ERROR_MOD_NOT_FOUND);
    return nullptr;
  }
  return g_load_library_w(nome);
}

HMODULE WINAPI SemDirect3D11ExW(LPCWSTR nome, HANDLE arquivo, DWORD opcoes) {
  if (EhDirect3D11(nome)) {
    ::SetLastError(ERROR_MOD_NOT_FOUND);
    return nullptr;
  }
  return g_load_library_ex_w(nome, arquivo, opcoes);
}

// Troca, só na tabela de importação de |modulo|, a função |nome| por |nova|. Os outros módulos do
// processo (captura de tela, codificação de vídeo) continuam usando o Direct3D normalmente.
bool TrocarImportacao(HMODULE modulo, const char* nome, void* nova,
                      void** original) {
  auto base = reinterpret_cast<BYTE*>(modulo);
  auto dos = reinterpret_cast<IMAGE_DOS_HEADER*>(base);
  if (dos->e_magic != IMAGE_DOS_SIGNATURE) return false;
  auto nt = reinterpret_cast<IMAGE_NT_HEADERS*>(base + dos->e_lfanew);
  if (nt->Signature != IMAGE_NT_SIGNATURE) return false;
  const auto& dir =
      nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
  if (!dir.VirtualAddress) return false;

  auto imp =
      reinterpret_cast<IMAGE_IMPORT_DESCRIPTOR*>(base + dir.VirtualAddress);
  for (; imp->Name; ++imp) {
    if (!imp->OriginalFirstThunk) continue;
    auto nomes =
        reinterpret_cast<IMAGE_THUNK_DATA*>(base + imp->OriginalFirstThunk);
    auto enderecos = reinterpret_cast<IMAGE_THUNK_DATA*>(base + imp->FirstThunk);
    for (; nomes->u1.AddressOfData; ++nomes, ++enderecos) {
      if (IMAGE_SNAP_BY_ORDINAL(nomes->u1.Ordinal)) continue;
      auto item = reinterpret_cast<IMAGE_IMPORT_BY_NAME*>(
          base + nomes->u1.AddressOfData);
      if (std::strcmp(reinterpret_cast<const char*>(item->Name), nome) != 0) {
        continue;
      }
      DWORD antes = 0;
      if (!::VirtualProtect(&enderecos->u1.Function, sizeof(void*),
                            PAGE_READWRITE, &antes)) {
        return false;
      }
      *original = reinterpret_cast<void*>(enderecos->u1.Function);
      enderecos->u1.Function = reinterpret_cast<ULONG_PTR>(nova);
      ::VirtualProtect(&enderecos->u1.Function, sizeof(void*), antes, &antes);
      return true;
    }
  }
  return false;
}

// Verdadeiro só quando o Windows respondeu e nenhum adaptador é uma placa de verdade.
bool SemPlacaDeVideo() {
  HMODULE dxgi = ::LoadLibraryExW(L"dxgi.dll", nullptr,
                                  LOAD_LIBRARY_SEARCH_SYSTEM32);
  if (!dxgi) return false;
  using CriarFabrica = HRESULT(WINAPI*)(REFIID, void**);
  auto criar = reinterpret_cast<CriarFabrica>(
      reinterpret_cast<void*>(::GetProcAddress(dxgi, "CreateDXGIFactory1")));
  IDXGIFactory1* fabrica = nullptr;
  if (!criar || FAILED(criar(__uuidof(IDXGIFactory1),
                             reinterpret_cast<void**>(&fabrica)))) {
    return false;
  }
  bool achou_placa = false;
  IDXGIAdapter1* adaptador = nullptr;
  for (UINT i = 0;
       !achou_placa && fabrica->EnumAdapters1(i, &adaptador) == S_OK; ++i) {
    DXGI_ADAPTER_DESC1 d = {};
    if (SUCCEEDED(adaptador->GetDesc1(&d))) {
      // 1414:008c é o "Microsoft Basic Render Driver".
      const bool basico = (d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0 ||
                          (d.VendorId == 0x1414 && d.DeviceId == 0x8c);
      achou_placa = !basico;
    }
    adaptador->Release();
  }
  fabrica->Release();
  return !achou_placa;
}

bool PrecisaDesenhoSimples(bool tecnico) {
  wchar_t escolha[16] = {};
  const DWORD n = ::GetEnvironmentVariableW(kEscolha, escolha, 16);
  if (n > 0 && n < 16) {
    if (::lstrcmpiW(escolha, L"simples") == 0) return true;
    if (::lstrcmpiW(escolha, L"placa") == 0) return false;
  }
  return !tecnico || ::GetSystemMetrics(SM_REMOTESESSION) != 0 || SemPlacaDeVideo();
}

}  // namespace

void EscolherDesenho(bool tecnico) {
  // Pode ter vindo do processo que abriu este.
  ::SetEnvironmentVariableW(kAtivo, nullptr);
  if (!PrecisaDesenhoSimples(tecnico)) return;

  HMODULE flutter = ::GetModuleHandleW(L"flutter_windows.dll");
  if (!flutter) return;
  const bool w = TrocarImportacao(
      flutter, "LoadLibraryW", reinterpret_cast<void*>(&SemDirect3D11W),
      reinterpret_cast<void**>(&g_load_library_w));
  const bool ex = TrocarImportacao(
      flutter, "LoadLibraryExW", reinterpret_cast<void*>(&SemDirect3D11ExW),
      reinterpret_cast<void**>(&g_load_library_ex_w));
  if (w || ex) ::SetEnvironmentVariableW(kAtivo, L"1");
}
