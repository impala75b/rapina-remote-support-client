import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/widgets/login.dart';
import 'package:get/get.dart';

/// Mostra quem está logado, ao lado do campo que inicia as conexões. O histórico da Rapina
/// só registra o técnico quando ele está logado, então a falta de login precisa ficar à vista.
class RapinaTecnico extends StatefulWidget {
  const RapinaTecnico({Key? key}) : super(key: key);

  @override
  State<RapinaTecnico> createState() => _RapinaTecnicoState();
}

class _RapinaTecnicoState extends State<RapinaTecnico> {
  Timer? _conferencia;

  @override
  void initState() {
    super.initState();
    // O login vence ou pode ser encerrado pelo painel com o aplicativo aberto.
    _conferencia = Timer.periodic(const Duration(minutes: 10), (_) {
      if (gFFI.userModel.isLogin) gFFI.userModel.refreshCurrentUser();
    });
  }

  @override
  void dispose() {
    _conferencia?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Obx(() {
      final logado = gFFI.userModel.isLogin;
      final nome = gFFI.userModel.displayNameOrUserName;
      return Row(
        children: [
          Icon(
            logado ? Icons.account_circle : Icons.account_circle_outlined,
            size: 18,
            color: logado ? MyTheme.accent : Colors.grey,
          ).marginOnly(right: 6),
          Flexible(
            child: Text(
              logado ? 'Técnico: $nome' : 'Técnico não identificado',
              overflow: TextOverflow.ellipsis,
            ),
          ),
          TextButton(
            onPressed: logado ? logOutConfirmDialog : loginDialog,
            child: Text(logado ? 'Sair' : 'Entrar'),
          ).marginOnly(left: 6),
        ],
      );
    });
  }
}
