import 'dart:convert';
import 'dart:typed_data';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/models/platform_model.dart';

const kRapinaMaximoImagens = 10;

/// Imagem anexada a um texto, já reduzida. [codigo] identifica o envio ao servidor.
class RapinaImagem {
  final Uint8List dados;
  final String base64;
  String? codigo;
  RapinaImagem(this.base64) : dados = base64Decode(base64);
}

/// Acrescenta a [imagens] os arquivos de [caminhos]; um caminho vazio é a imagem copiada.
/// Devolve a mensagem de erro, ou null.
Future<String?> rapinaAnexar(
    List<RapinaImagem> imagens, List<String> caminhos) async {
  String? falha;
  for (final caminho in caminhos) {
    if (imagens.length >= kRapinaMaximoImagens) {
      return 'O limite é de $kRapinaMaximoImagens imagens.';
    }
    final r = await bind.mainRapinaImagem(caminho: caminho);
    if (r.startsWith('erro:')) {
      falha = r.substring(5);
    } else {
      imagens.add(RapinaImagem(r));
    }
  }
  return falha;
}

Future<List<String>> rapinaEscolherImagens() async {
  final escolha = await FilePicker.platform.pickFiles(
      type: FileType.custom,
      allowedExtensions: ['png', 'jpg', 'jpeg', 'webp'],
      allowMultiple: true);
  return escolha?.paths.whereType<String>().toList() ?? [];
}

/// Chama [colar] no Ctrl+V com imagem. Um texto copiado de planilha ou editor também leva uma
/// imagem junto, e aí vale o texto.
class RapinaColarImagem extends StatelessWidget {
  final VoidCallback colar;
  final Widget child;
  const RapinaColarImagem({Key? key, required this.colar, required this.child})
      : super(key: key);

  @override
  Widget build(BuildContext context) {
    return Focus(
      canRequestFocus: false,
      onKeyEvent: (_, tecla) {
        if (tecla is KeyDownEvent &&
            tecla.logicalKey == LogicalKeyboardKey.keyV &&
            HardwareKeyboard.instance.isControlPressed) {
          Clipboard.getData(Clipboard.kTextPlain).then((texto) {
            if (texto?.text?.isNotEmpty != true) colar();
          });
        }
        return KeyEventResult.ignored;
      },
      child: child,
    );
  }
}

Widget rapinaMiniatura(RapinaImagem i, VoidCallback? remover) {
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
