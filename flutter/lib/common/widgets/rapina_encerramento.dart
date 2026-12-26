import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/models/model.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/utils/http_service.dart' as http;

const _maximoImagens = 10;

/// Imagem anexada ao que vai para a programação. [codigo] vem do servidor depois do envio.
class _Imagem {
  final Uint8List dados;
  final String base64;
  String? codigo;
  _Imagem(this.base64) : dados = base64Decode(base64);
}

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
  final imagens = <_Imagem>[];
  bool gravando = false;
  bool abrindo = false;
  String? erro;

  return await ffi.dialogManager.show<bool>((setState, close, context) {
    /// Só fecha se o servidor confirmou; senão o texto continua na tela.
    Future<bool> gravar() async {
      if (resumo.text.trim().isEmpty &&
          programacao.text.trim().isEmpty &&
          imagens.isEmpty) {
        return true;
      }
      if (imagens.isNotEmpty && programacao.text.trim().isEmpty) {
        setState(() => erro =
            'Escreva o que deve ser levado à programação com as imagens.');
        return false;
      }
      setState(() {
        gravando = true;
        erro = null;
      });
      final falha = await _enviar(
          bind.sessionGetAuditGuid(sessionId: ffi.sessionId),
          resumo.text,
          programacao.text,
          imagens);
      if (falha != null) {
        setState(() {
          gravando = false;
          erro = falha;
        });
      }
      return falha == null;
    }

    /// Com o caminho vazio, usa a imagem da área de transferência.
    Future<void> anexar(List<String> caminhos) async {
      if (gravando || abrindo) return;
      setState(() {
        abrindo = true;
        erro = null;
      });
      String? falha;
      for (final caminho in caminhos) {
        if (imagens.length >= _maximoImagens) {
          falha = 'O limite é de $_maximoImagens imagens.';
          break;
        }
        final r = await bind.mainRapinaImagem(caminho: caminho);
        if (r.startsWith('erro:')) {
          falha = r.substring(5);
        } else {
          imagens.add(_Imagem(r));
        }
      }
      setState(() {
        abrindo = false;
        erro = falha;
      });
    }

    escolher() async {
      final escolha = await FilePicker.platform.pickFiles(
          type: FileType.custom,
          allowedExtensions: ['png', 'jpg', 'jpeg', 'webp'],
          allowMultiple: true);
      final caminhos = escolha?.paths.whereType<String>().toList() ?? [];
      if (caminhos.isNotEmpty) await anexar(caminhos);
    }

    /// Ctrl+V com imagem. Um texto copiado de planilha ou editor também leva uma imagem junto,
    /// e aí vale o texto.
    colar() async {
      final texto = await Clipboard.getData(Clipboard.kTextPlain);
      if (texto?.text?.isNotEmpty == true) return;
      await anexar(['']);
    }

    salvar() async {
      if (gravando || abrindo) return;
      if (resumo.text.trim().isEmpty &&
          programacao.text.trim().isEmpty &&
          imagens.isEmpty) {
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
      content: Focus(
        canRequestFocus: false,
        onKeyEvent: (_, tecla) {
          if (tecla is KeyDownEvent &&
              tecla.logicalKey == LogicalKeyboardKey.keyV &&
              HardwareKeyboard.instance.isControlPressed) {
            colar();
          }
          return KeyEventResult.ignored;
        },
        child: SizedBox(
          width: 460,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (encerradaPorMim)
                const Text('Encerrar o atendimento',
                    style: TextStyle(fontSize: 21))
              else
                SelectionArea(
                    child: msgboxContent(type, title ?? '', text ?? '')),
              const SizedBox(height: 16),
              _campo('Resumo do que foi feito', resumo, autofocus: true),
              const SizedBox(height: 12),
              _campo('O que deve ser levado à programação (opcional)',
                  programacao),
              const SizedBox(height: 4),
              Wrap(
                spacing: 8,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  TextButton.icon(
                    onPressed: gravando || abrindo ? null : escolher,
                    icon: const Icon(Icons.image_outlined, size: 18),
                    label: const Text('Anexar imagens'),
                  ),
                  TextButton.icon(
                    onPressed: gravando || abrindo ? null : () => anexar(['']),
                    icon: const Icon(Icons.content_paste, size: 18),
                    label: const Text('Colar imagem (Ctrl+V)'),
                  ),
                ],
              ),
              if (imagens.isNotEmpty)
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    for (final i in imagens)
                      _miniatura(
                          i,
                          gravando
                              ? null
                              : () => setState(() => imagens.remove(i))),
                  ],
                ).marginOnlyTop(4),
              if (erro != null)
                Text(erro!, style: const TextStyle(color: Colors.red))
                    .marginOnlyTop(8),
              if (gravando || abrindo)
                const LinearProgressIndicator().marginOnlyTop(8),
            ],
          ),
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

Widget _miniatura(_Imagem i, VoidCallback? remover) {
  return Stack(
    children: [
      Container(
        width: 72,
        height: 54,
        decoration: BoxDecoration(border: Border.all(color: Colors.grey)),
        child: Image.memory(i.dados, fit: BoxFit.cover, cacheWidth: 144),
      ),
      Positioned(
        right: 0,
        top: 0,
        child: Tooltip(
          message: 'Remover imagem',
          child: InkWell(
            onTap: remover,
            child: Container(
              color: Colors.black54,
              padding: const EdgeInsets.all(2),
              child: const Icon(Icons.close, size: 14, color: Colors.white),
            ),
          ),
        ),
      ),
    ],
  );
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

/// Devolve a mensagem de erro, ou null quando gravou. As imagens vão antes, uma por vez; numa nova
/// tentativa, as que já chegaram não são enviadas de novo.
Future<String?> _enviar(String guid, String resumo, String programacao,
    List<_Imagem> imagens) async {
  try {
    final api = await bind.mainGetApiServer();
    for (final i in imagens) {
      if (i.codigo != null) continue;
      final r = await http.post(Uri.parse('$api/api/v1/imagens'),
          headers: _cabecalhos(), body: jsonEncode({'dados': i.base64}));
      if (r.statusCode != 201) return _falha(r);
      i.codigo = jsonDecode(r.body)['id'] as String;
    }
    final r = await http
        .put(
          Uri.parse('$api/api/audit'),
          headers: _cabecalhos(),
          body: jsonEncode({
            'guid': guid,
            'note': resumo,
            'programacao': programacao,
            'imagens': [for (final i in imagens) i.codigo],
          }),
        )
        .timeout(const Duration(seconds: 15));
    return r.statusCode == 200 ? null : _falha(r);
  } catch (e) {
    debugPrint('Resumo do atendimento não enviado: $e');
    return _semResposta;
  }
}

const _semResposta =
    'O servidor não respondeu. Tente de novo, ou copie o texto e escreva depois no painel.';

Map<String, String> _cabecalhos() =>
    getHttpHeaders()..['Content-Type'] = 'application/json';

String _falha(http.Response r) {
  if (r.statusCode == 401) {
    return 'Seu login terminou. Copie o texto e escreva depois no painel.';
  }
  if (r.statusCode >= 500) return _semResposta;
  try {
    // As rotas do painel respondem com detail, e as do aplicativo com error.
    final corpo = jsonDecode(r.body);
    final erro = corpo['error'] ?? corpo['detail'];
    if (erro is String) return erro;
  } catch (_) {}
  return 'O servidor não aceitou o resumo. Copie o texto e escreva depois no painel.';
}
