import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/models/model.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/utils/http_service.dart' as http;

/// Janela do fim do atendimento: o resumo do que foi feito e o que vai para a programação.
/// O técnico pode encerrar sem escrever; a sessão aparece no painel como "sem resumo".
///
/// Devolve true quando a pessoa desiste de encerrar. [type] vem preenchido quando a conexão já
/// caiu ou foi encerrada pelo outro lado.
Future<bool?> rapinaDialogoEncerramento({
  required FFI ffi,
  String? type,
  String? title,
  String? text,
}) async {
  final encerradaPorMim = type == null;
  final resumo = TextEditingController();
  final programacao = TextEditingController();
  bool gravando = false;
  String? erro;

  return await ffi.dialogManager.show<bool>((setState, close, context) {
    /// Só fecha se o servidor confirmou; senão o texto continua na tela.
    Future<bool> gravar() async {
      if (resumo.text.trim().isEmpty && programacao.text.trim().isEmpty) {
        return true;
      }
      setState(() {
        gravando = true;
        erro = null;
      });
      final falha = await _enviar(
          bind.sessionGetAuditGuid(sessionId: ffi.sessionId),
          resumo.text,
          programacao.text);
      if (falha != null) {
        setState(() {
          gravando = false;
          erro = falha;
        });
      }
      return falha == null;
    }

    salvar() async {
      if (gravando) return;
      if (resumo.text.trim().isEmpty && programacao.text.trim().isEmpty) {
        setState(() => erro =
            'Escreva o resumo ou escolha "Encerrar sem resumo". Dá para escrever depois, no painel.');
        return;
      }
      if (await gravar()) close(false);
    }

    voltar() {
      if (!gravando) close(encerradaPorMim);
    }

    reconectar(bool viaRelay) async {
      if (gravando || !await gravar()) return;
      close(true);
      ffi.ffiModel.reconnect(ffi.dialogManager, ffi.sessionId, viaRelay);
    }

    return CustomAlertDialog(
      title: null,
      contentBoxConstraints: const BoxConstraints(maxWidth: 480),
      content: SizedBox(
        width: 460,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (encerradaPorMim)
              const Text('Encerrar o atendimento',
                  style: TextStyle(fontSize: 21))
            else
              SelectionArea(child: msgboxContent(type, title ?? '', text ?? '')),
            const SizedBox(height: 16),
            _campo('Resumo do que foi feito', resumo, autofocus: true),
            const SizedBox(height: 12),
            _campo('O que deve ser levado à programação (opcional)', programacao),
            if (erro != null)
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: Text(erro!, style: const TextStyle(color: Colors.red)),
              ),
            if (gravando) const LinearProgressIndicator().marginOnlyTop(8),
          ],
        ),
      ),
      actions: [
        if (encerradaPorMim)
          dialogButton('Voltar',
              onPressed: gravando ? null : voltar, isOutline: true),
        if (type == 'relay-hint' || type == 'relay-hint2')
          dialogButton('Retry',
              onPressed: gravando ? null : () => reconectar(false),
              isOutline: true),
        if (type == 'relay-hint2')
          dialogButton('Connect via relay',
              onPressed: gravando ? null : () => reconectar(true),
              isOutline: true),
        dialogButton('Encerrar sem resumo',
            onPressed: gravando ? null : () => close(false), isOutline: true),
        dialogButton('Salvar e encerrar', onPressed: gravando ? null : salvar),
      ],
      onCancel: voltar,
    );
  });
}

extension on Widget {
  Widget marginOnlyTop(double top) =>
      Padding(padding: EdgeInsets.only(top: top), child: this);
}

Widget _campo(String rotulo, TextEditingController controller,
    {bool autofocus = false}) {
  return Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(rotulo, style: const TextStyle(fontWeight: FontWeight.w500)),
      const SizedBox(height: 6),
      TextField(
        controller: controller,
        autofocus: autofocus,
        keyboardType: TextInputType.multiline,
        textInputAction: TextInputAction.newline,
        minLines: 3,
        maxLines: 5,
        maxLength: 4000,
        decoration: InputDecoration(
          border: OutlineInputBorder(borderRadius: BorderRadius.circular(8)),
          contentPadding: const EdgeInsets.all(12),
          counterText: '',
        ),
      ).workaroundFreezeLinuxMint(),
    ],
  );
}

/// Devolve a mensagem de erro, ou null quando gravou.
Future<String?> _enviar(String guid, String resumo, String programacao) async {
  const semResposta =
      'O servidor não respondeu. Tente de novo, ou copie o texto e escreva depois no painel.';
  try {
    final api = await bind.mainGetApiServer();
    final resposta = await http
        .put(
          Uri.parse('$api/api/audit'),
          headers: getHttpHeaders()..['Content-Type'] = 'application/json',
          body: jsonEncode(
              {'guid': guid, 'note': resumo, 'programacao': programacao}),
        )
        .timeout(const Duration(seconds: 15));
    if (resposta.statusCode == 200) return null;
    if (resposta.statusCode == 401) {
      return 'Seu login terminou. Copie o texto e escreva depois no painel.';
    }
    if (resposta.statusCode >= 500) return semResposta;
    try {
      final erro = jsonDecode(resposta.body)['error'];
      if (erro is String) return erro;
    } catch (_) {}
    return 'O servidor não aceitou o resumo. Copie o texto e escreva depois no painel.';
  } catch (e) {
    debugPrint('Resumo do atendimento não enviado: $e');
    return semResposta;
  }
}
