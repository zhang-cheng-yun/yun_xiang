package com.example.chatapp.ui.diagnostics

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.example.chatapp.AppGraph

/**
 * 网络层诊断界面。
 *
 * 打开 App 后自动跑一遍，把每一步的结果列出来。
 * 全部绿色就说明 A1（网络层）通过，可以继续做登录页。
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DiagnosticsScreen(vm: DiagnosticsViewModel) {
    val state by vm.state.collectAsStateWithLifecycle()

    // 进入界面就自动跑一次
    LaunchedEffect(Unit) {
        vm.runAll()
    }

    val passed = state.results.count { it.state == CheckResult.State.Passed }
    val failed = state.results.count { it.state == CheckResult.State.Failed }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("网络层诊断") },
                actions = {
                    Button(
                        onClick = { vm.runAll() },
                        modifier = Modifier.padding(end = 8.dp),
                    ) {
                        Text("重新检查")
                    }
                },
            )
        }
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
        ) {
            // 汇总条
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(
                        when {
                            failed > 0 -> Color(0xFFFFEBEE)
                            state.finished -> Color(0xFFE8F5E9)
                            else -> MaterialTheme.colorScheme.surfaceVariant
                        }
                    )
                    .padding(horizontal = 16.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                when {
                    failed > 0 -> Text(
                        "✗ $failed 项失败，$passed 项通过",
                        color = Color(0xFFC62828),
                        fontWeight = FontWeight.Bold,
                    )
                    state.finished -> Text(
                        "✓ 全部 $passed 项通过",
                        color = Color(0xFF2E7D32),
                        fontWeight = FontWeight.Bold,
                    )
                    else -> Text("检查中…（$passed 项已通过）")
                }
            }

            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = androidx.compose.foundation.layout.PaddingValues(16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                itemsIndexed(state.results) { index, result ->
                    CheckRow(index + 1, result)
                }
            }
        }
    }
}

@Composable
private fun CheckRow(index: Int, result: CheckResult) {
    Row(verticalAlignment = Alignment.Top) {
        // 状态图标
        when (result.state) {
            CheckResult.State.Pending -> StatusDot(Color(0xFFBDBDBD))
            CheckResult.State.Running -> CircularProgressIndicator(
                modifier = Modifier.size(16.dp),
                strokeWidth = 2.dp,
            )
            CheckResult.State.Passed -> StatusDot(Color(0xFF43A047), "✓")
            CheckResult.State.Failed -> StatusDot(Color(0xFFE53935), "✗")
            CheckResult.State.Skipped -> StatusDot(Color(0xFFFB8C00), "–")
        }

        Spacer(Modifier.width(10.dp))

        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = "$index. ${result.name}",
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = if (result.state == CheckResult.State.Failed) FontWeight.Bold
                else FontWeight.Normal,
                color = when (result.state) {
                    CheckResult.State.Pending -> MaterialTheme.colorScheme.onSurfaceVariant
                    CheckResult.State.Failed -> Color(0xFFC62828)
                    else -> MaterialTheme.colorScheme.onSurface
                },
            )
            if (result.detail.isNotEmpty()) {
                Spacer(Modifier.height(2.dp))
                Text(
                    text = result.detail,
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun StatusDot(color: Color, symbol: String = "") {
    Row(
        modifier = Modifier
            .size(16.dp)
            .background(color, CircleShape),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (symbol.isNotEmpty()) {
            Text(symbol, color = Color.White, fontSize = 10.sp, fontWeight = FontWeight.Bold)
        }
    }
}
