import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/models/platform_model.dart';

/// Situação da atualização automática, na tela "Sobre". Quem procura e instala é o serviço; aqui a
/// pessoa só acompanha e pode pedir para procurar agora.
class RapinaAtualizacao extends StatefulWidget {
  const RapinaAtualizacao({Key? key}) : super(key: key);

  @override
  State<RapinaAtualizacao> createState() => _RapinaAtualizacaoState();
}

class _RapinaAtualizacaoState extends State<RapinaAtualizacao> {
  Timer? _leitura;
  bool _lendo = false;
  Map<String, dynamic>? _situacao;

  @override
  void initState() {
    super.initState();
    _ler();
    _leitura = Timer.periodic(const Duration(seconds: 2), (_) => _ler());
  }

  @override
  void dispose() {
    _leitura?.cancel();
    super.dispose();
  }

  Future<void> _ler({bool procurar = false}) async {
    // Com o serviço parado, cada leitura leva até um segundo para desistir.
    if (_lendo && !procurar) return;
    _lendo = true;
    try {
      final texto = await bind.mainRapinaAtualizacao(procurar: procurar);
      if (!mounted) return;
      setState(() => _situacao = texto.isEmpty ? {} : jsonDecode(texto));
    } finally {
      _lendo = false;
    }
  }

  @override
  Widget build(BuildContext context) {
    final situacao = _situacao;
    if (situacao == null) return const SizedBox.shrink();
    if (situacao.isEmpty) {
      return const Text(
          'A atualização automática funciona com o aplicativo instalado e o serviço ligado.');
    }
    final fase = situacao['fase'] as String;
    final ocupado = ['procurando', 'baixando', 'instalando'].contains(fase);
    return Row(children: [
      Flexible(
          child: Text(textoDaAtualizacao(fase, situacao['versao'] as String,
              situacao['mensagem'] as String))),
      const SizedBox(width: 12),
      OutlinedButton(
        onPressed: ocupado ? null : () => _ler(procurar: true),
        child: Text(['aguardando', 'falhou'].contains(fase)
            ? 'Atualizar agora'
            : 'Procurar atualização'),
      ),
    ]);
  }
}

String textoDaAtualizacao(String fase, String versao, String mensagem) {
  switch (fase) {
    case 'procurando':
      return 'Procurando atualização…';
    case 'atual':
      return 'Este computador está com a versão mais nova.';
    case 'baixando':
      return 'Baixando a versão $versao…';
    case 'aguardando':
      return 'Versão $versao pronta para instalar. $mensagem';
    case 'instalando':
      return 'Instalando a versão $versao. O aplicativo fecha e abre de novo sozinho.';
    case 'falhou':
      return mensagem;
    default:
      return 'As atualizações são automáticas.';
  }
}
