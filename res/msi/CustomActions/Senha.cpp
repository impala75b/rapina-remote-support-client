// Rapina: senha permanente de conexão pedida na instalação.
//
// ConferirSenhaTela  roda na tela da senha e devolve o erro na propriedade SenhaErro.
// PrepararSenha      confere de novo na instalação, que também aceita SENHA na linha de comando.
// GravarSenha        entrega a senha ao aplicativo recém-instalado, antes de o serviço começar.
//
// A senha não pode aparecer no registro (/l*v) nem na linha de comando de processo nenhum.
#include "pch.h"
#include <strutil.h>
#include <userenv.h>
#include <cwctype>
#include <string>

#pragma comment(lib, "Userenv.lib")

static const size_t SENHA_MINIMO = 8;
static const size_t SENHA_MAXIMO = 64;
static const DWORD ESPERA_GRAVAR = 60000;

static std::wstring Propriedade(LPCWSTR nome)
{
    LPWSTR valor = NULL;
    std::wstring texto;
    if (SUCCEEDED(WcaGetProperty(nome, &valor)) && valor)
    {
        texto = valor;
        SecureZeroMemory(valor, wcslen(valor) * sizeof(wchar_t));
    }
    ReleaseStr(valor);
    return texto;
}

static void Apagar(std::wstring& s)
{
    if (!s.empty()) SecureZeroMemory(&s[0], s.size() * sizeof(wchar_t));
    s.clear();
}

static bool Tem(const std::wstring& s, wchar_t de, wchar_t ate)
{
    for (wchar_t c : s)
    {
        if (c >= de && c <= ate) return true;
    }
    return false;
}

// As mesmas regras da tela "Configurar senha permanente" do aplicativo. NULL quando está certa.
static LPCWSTR ErroDaSenha(const std::wstring& s)
{
    if (s.size() < SENHA_MINIMO || !Tem(s, L'0', L'9') || !Tem(s, L'A', L'Z') || !Tem(s, L'a', L'z'))
    {
        return L"A senha precisa ter 8 caracteres ou mais, com letra mai\u00FAscula, letra min\u00FAscula e n\u00FAmero.";
    }
    if (s.size() > SENHA_MAXIMO)
    {
        return L"A senha pode ter no m\u00E1ximo 64 caracteres.";
    }
    if (iswspace(s.front()) || iswspace(s.back()))
    {
        return L"A senha n\u00E3o pode come\u00E7ar nem terminar com espa\u00E7o.";
    }
    return NULL;
}

static void Mensagem(INSTALLMESSAGE tipo, LPCWSTR texto)
{
    PMSIHANDLE registro(MsiCreateRecord(1));
    if (registro)
    {
        MsiRecordSetStringW(registro, 0, texto);
        MsiProcessMessage(WcaGetInstallHandle(), tipo, registro);
    }
}

UINT __stdcall ConferirSenhaTela(__in MSIHANDLE hInstall)
{
    HRESULT hr = S_OK;
    LPCWSTR erro = NULL;
    std::wstring senha, confirmacao;

    hr = WcaInitialize(hInstall, "ConferirSenhaTela");
    ExitOnFailure(hr, "Failed to initialize");

    senha = Propriedade(L"SENHA");
    confirmacao = Propriedade(L"SENHA_CONFIRMACAO");
    if (senha.empty() && confirmacao.empty())
    {
        // Numa atualização, em branco mantém o que o computador já usa.
        if (Propriedade(L"SENHA_OPCIONAL").empty()) erro = L"Digite a senha de conex\u00E3o.";
    }
    else if (senha != confirmacao)
    {
        erro = L"As duas senhas n\u00E3o s\u00E3o iguais.";
    }
    else
    {
        erro = ErroDaSenha(senha);
    }
    hr = WcaSetProperty(L"SenhaErro", erro ? erro : L"");
    ExitOnFailure(hr, "Failed to set SenhaErro");

LExit:
    Apagar(senha);
    Apagar(confirmacao);
    return WcaFinalize(SUCCEEDED(hr) ? ERROR_SUCCESS : ERROR_INSTALL_FAILURE);
}

UINT __stdcall PrepararSenha(__in MSIHANDLE hInstall)
{
    HRESULT hr = S_OK;
    LPCWSTR erro = NULL;
    std::wstring senha, dados;

    hr = WcaInitialize(hInstall, "PrepararSenha");
    ExitOnFailure(hr, "Failed to initialize");

    senha = Propriedade(L"SENHA");
    erro = ErroDaSenha(senha);
    if (erro)
    {
        Mensagem(INSTALLMESSAGE_ERROR, erro);
        hr = E_INVALIDARG;
        ExitOnFailure(hr, "SENHA recusada");
    }
    // MsiSetProperty direto, sem texto formatado: colchetes e chaves na senha ficam como estão.
    dados = Propriedade(L"SenhaExe") + L"|" + senha;
    if (ERROR_SUCCESS != MsiSetPropertyW(hInstall, L"GravarSenha", dados.c_str()))
    {
        hr = E_FAIL;
        ExitOnFailure(hr, "Failed to set GravarSenha");
    }

LExit:
    Apagar(senha);
    Apagar(dados);
    return WcaFinalize(SUCCEEDED(hr) ? ERROR_SUCCESS : ERROR_INSTALL_FAILURE);
}

// Variáveis de ambiente da conta deste processo (SYSTEM). As do instalador podem ser as da pessoa que
// instala, e o Windows usa USERPROFILE para dizer onde fica a pasta de configuração.
static LPVOID AmbienteDaConta()
{
    LPVOID ambiente = NULL;
    HANDLE token = NULL;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE, &token)
        || !CreateEnvironmentBlock(&ambiente, token, FALSE))
    {
        WcaLog(LOGMSG_STANDARD, "Gravar a senha: sem o ambiente da conta, erro %lu", GetLastError());
        ambiente = NULL;
    }
    if (token) CloseHandle(token);
    return ambiente;
}

// Roda o aplicativo com a senha na entrada padrão.
static bool Entregar(const std::wstring& exe, const std::wstring& senha)
{
    char utf8[SENHA_MAXIMO * 4 + 1] = { 0 };
    int bytes = WideCharToMultiByte(CP_UTF8, 0, senha.c_str(), (int)senha.size(), utf8, sizeof(utf8), NULL, NULL);
    if (bytes <= 0) return false;

    bool certo = false;
    HANDLE ler = NULL, escrever = NULL;
    SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, TRUE };
    if (CreatePipe(&ler, &escrever, &sa, 0))
    {
        SetHandleInformation(escrever, HANDLE_FLAG_INHERIT, 0);
        STARTUPINFOW si = { 0 };
        si.cb = sizeof(si);
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = ler;
        PROCESS_INFORMATION pi = { 0 };
        std::wstring comando = L"\"" + exe + L"\" --senha-do-instalador";
        LPVOID ambiente = AmbienteDaConta();
        if (CreateProcessW(exe.c_str(), &comando[0], NULL, NULL, TRUE, CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT, ambiente, NULL, &si, &pi))
        {
            CloseHandle(ler);
            ler = NULL;
            DWORD escritos = 0;
            WriteFile(escrever, utf8, (DWORD)bytes, &escritos, NULL);
            CloseHandle(escrever);
            escrever = NULL;
            DWORD codigo = 1;
            if (WaitForSingleObject(pi.hProcess, ESPERA_GRAVAR) == WAIT_OBJECT_0)
            {
                GetExitCodeProcess(pi.hProcess, &codigo);
            }
            else
            {
                TerminateProcess(pi.hProcess, 1);
            }
            WcaLog(LOGMSG_STANDARD, "Gravar a senha terminou com %lu", codigo);
            certo = codigo == 0;
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
        }
        else
        {
            WcaLog(LOGMSG_STANDARD, "Gravar a senha: o aplicativo nao abriu, erro %lu", GetLastError());
        }
        if (ambiente) DestroyEnvironmentBlock(ambiente);
        if (ler) CloseHandle(ler);
        if (escrever) CloseHandle(escrever);
    }
    SecureZeroMemory(utf8, sizeof(utf8));
    return certo;
}

UINT __stdcall GravarSenha(__in MSIHANDLE hInstall)
{
    HRESULT hr = S_OK;
    std::wstring dados, senha;
    size_t corte = 0;

    hr = WcaInitialize(hInstall, "GravarSenha");
    ExitOnFailure(hr, "Failed to initialize");

    dados = Propriedade(L"CustomActionData");
    corte = dados.find(L'|');
    if (corte != std::wstring::npos) senha = dados.substr(corte + 1);
    if (senha.empty() || !Entregar(dados.substr(0, corte), senha))
    {
        // O aplicativo fica instalado: sem a senha, ele segue aceitando só pelo clique.
        Mensagem((INSTALLMESSAGE)(INSTALLMESSAGE_WARNING | MB_OK | MB_ICONWARNING),
            L"O aplicativo foi instalado, mas a senha de conex\u00E3o n\u00E3o foi gravada. "
            L"Configure a senha no aplicativo, em Configura\u00E7\u00F5es > Seguran\u00E7a.");
    }

LExit:
    Apagar(dados);
    Apagar(senha);
    return WcaFinalize(SUCCEEDED(hr) ? ERROR_SUCCESS : ERROR_INSTALL_FAILURE);
}
